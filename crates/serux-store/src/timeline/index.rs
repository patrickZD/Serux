//! Reading the files line by line and turning frames and events into index entries.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

use serde_json::Value;
use serux_types::frame::{Direction, FrameBody, LogFrame, SubChannel};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::types::{Agg, Entry, FileKind, What};
use super::{Source, Timeline, GAP_MS};
use crate::frame_codec::decode_body;

/// Events that are rows of their own, whatever else they carry.
const SYSTEM_EVENTS: [&str; 4] = ["mode.changed", "connection.state", "takeover", "stop"];

fn ms_of(ts: OffsetDateTime) -> i64 {
    i64::try_from(ts.unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}

impl Timeline {
    /// Read up to `budget` complete lines of `file` from where it stopped.
    pub(super) fn read_file(&mut self, file: usize, budget: usize) -> usize {
        let Ok(handle) = File::open(&self.files[file].path) else {
            return 0;
        };
        let mut reader = BufReader::new(handle);
        if reader
            .seek(SeekFrom::Start(self.files[file].offset))
            .is_err()
        {
            return 0;
        }
        let (mut used, mut buf) = (0, Vec::new());
        while used < budget {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                // A last line without its newline is still being written, or a crash left it.
                Ok(_) if buf.last() != Some(&b'\n') => break,
                Ok(n) => {
                    let pos = self.files[file].offset;
                    self.files[file].offset += n as u64;
                    used += 1;
                    self.take_line(file, pos, &buf);
                }
            }
        }
        used
    }

    fn take_line(&mut self, file: usize, pos: u64, line: &[u8]) {
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        let done = match self.files[file].kind {
            FileKind::Conn => self.take_frame(file, pos, line),
            FileKind::Events => self.take_event(file, pos, line),
        };
        if done.is_none() {
            self.unreadable += 1;
        }
    }

    fn take_frame(&mut self, file: usize, pos: u64, line: &[u8]) -> Option<()> {
        let frame: LogFrame = serde_json::from_slice(line).ok()?;
        // The output of an AI action belongs to its row, not to the device's own output.
        if frame.ch == Some(SubChannel::Exec) {
            return Some(());
        }
        let ms = ms_of(frame.ts);
        match frame.dir {
            Direction::Tx => self.take_typed(file, pos, ms, &frame.body),
            Direction::Rx => self.take_received(file, pos, ms),
        }
        Some(())
    }

    fn take_typed(&mut self, file: usize, pos: u64, ms: i64, body: &FrameBody) {
        let conn = self.files[file].conn;
        if matches!(body, FrameBody::SecretRedacted) {
            self.files[file].input = None;
            self.push(Entry {
                ms,
                source: Source::Input,
                conn,
                what: What::Secret,
            });
            return;
        }
        let bytes = decode_body(body).ok().flatten().unwrap_or_default();
        let id = match self.files[file].input {
            Some(id) => {
                if let What::Frames { frames, .. } = &mut self.entries[id].what {
                    *frames += 1;
                }
                id
            }
            None => self.push(Entry {
                ms,
                source: Source::Input,
                conn,
                what: What::Frames {
                    file,
                    pos,
                    frames: 1,
                },
            }),
        };
        // Enter ends the line; the next typed byte starts another row.
        let enter = bytes.iter().any(|&b| b == b'\r' || b == b'\n');
        self.files[file].input = if enter { None } else { Some(id) };
    }

    fn take_received(&mut self, file: usize, pos: u64, ms: i64) {
        let conn = self.files[file].conn;
        if let Some((id, last)) = self.files[file].output {
            if ms - last <= GAP_MS {
                if let What::Frames { frames, .. } = &mut self.entries[id].what {
                    *frames += 1;
                }
                self.files[file].output = Some((id, ms));
                return;
            }
        }
        let id = self.push(Entry {
            ms,
            source: Source::Output,
            conn,
            what: What::Frames {
                file,
                pos,
                frames: 1,
            },
        });
        self.files[file].output = Some((id, ms));
    }

    fn take_event(&mut self, file: usize, pos: u64, line: &[u8]) -> Option<()> {
        let v: Value = serde_json::from_slice(line).ok()?;
        let kind = v.get("type")?.as_str()?;
        let ts = OffsetDateTime::parse(v.get("ts")?.as_str()?, &Rfc3339).ok()?;
        let conn = match v.get("connection_id").and_then(Value::as_str) {
            Some(name) => self.intern(name),
            None => 0,
        };
        let ms = ms_of(ts);
        if SYSTEM_EVENTS.contains(&kind) {
            let what = What::Event { file, pos };
            self.push(Entry {
                ms,
                source: Source::System,
                conn,
                what,
            });
        } else if kind.starts_with("action.") {
            let id = v.get("action_id").and_then(Value::as_str)?;
            self.take_action(file, pos, (ms, conn), id, kind, v.get("payload")?);
        }
        Some(())
    }

    fn take_action(
        &mut self,
        file: usize,
        pos: u64,
        (ms, conn): (i64, u16),
        id: &str,
        kind: &str,
        payload: &Value,
    ) {
        let entry = match self.actions.get(id) {
            Some(&entry) => entry,
            None => {
                let what = What::Action(Box::new(Agg {
                    status: "proposed".into(),
                    ..Agg::default()
                }));
                let entry = self.push(Entry {
                    ms,
                    source: Source::Action,
                    conn,
                    what,
                });
                self.actions.insert(id.to_owned(), entry);
                entry
            }
        };
        let Entry {
            what: What::Action(agg),
            ..
        } = &mut self.entries[entry]
        else {
            return;
        };
        if agg.conversation_id.is_none() {
            let id = payload.get("conversation_id").and_then(Value::as_str);
            agg.conversation_id = id.filter(|s| !s.is_empty()).map(str::to_owned);
        }
        if agg.model.is_empty() {
            agg.model = text(payload, "model").unwrap_or_default();
        }
        add_to(agg, kind, payload, (file, pos));
    }

    /// Add an entry; the order is sorted again at the end of the step when it came out of turn.
    fn push(&mut self, entry: Entry) -> usize {
        let id = self.entries.len();
        if self
            .order
            .last()
            .is_some_and(|&last| self.entries[last].ms > entry.ms)
        {
            self.sorted = false;
        }
        self.entries.push(entry);
        self.order.push(id);
        id
    }
}

fn text(payload: &Value, key: &str) -> Option<String> {
    payload.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// What one `action.*` event adds to its action.
fn add_to(agg: &mut Agg, kind: &str, payload: &Value, at: (usize, u64)) {
    match kind {
        "action.proposed" => agg.proposed = Some(at),
        "action.decided" => {
            agg.risk = text(payload, "risk").unwrap_or_default();
            agg.verdict = text(payload, "verdict").unwrap_or_default();
            agg.rule_id = payload
                .get("rule_ids")
                .and_then(Value::as_array)
                .and_then(|ids| ids.first())
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        "action.approved" => agg.approver = text(payload, "by").unwrap_or_default(),
        "action.rejected" => {
            agg.approver = text(payload, "by").unwrap_or_default();
            agg.status = "rejected".into();
        }
        "action.started" => agg.status = "running".into(),
        "action.finished" => {
            agg.status = text(payload, "status").unwrap_or_default();
            agg.exit_code = payload
                .get("exit_code")
                .and_then(Value::as_i64)
                .and_then(|c| i32::try_from(c).ok());
            agg.duration_ms = payload.get("duration_ms").and_then(Value::as_u64);
        }
        _ => {}
    }
}
