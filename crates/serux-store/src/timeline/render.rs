//! The text of a row, read again from the file it came from.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};

use serde_json::Value;
use serux_types::frame::{Direction, LogFrame, SubChannel};

use super::types::{ActionRow, Agg, Entry, FileState, What};
use super::{Row, Source, DETAIL_CHARS, TEXT_CHARS};
use crate::frame_codec::decode_body;

/// The files of a session, opened when a row first needs them and kept for the page.
pub(super) struct Reader<'a> {
    files: &'a [FileState],
    open: HashMap<usize, BufReader<File>>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(files: &'a [FileState]) -> Self {
        Self {
            files,
            open: HashMap::new(),
        }
    }

    fn at(&mut self, file: usize, pos: u64) -> Option<&mut BufReader<File>> {
        if !self.open.contains_key(&file) {
            let handle = File::open(&self.files.get(file)?.path).ok()?;
            self.open.insert(file, BufReader::new(handle));
        }
        let reader = self.open.get_mut(&file)?;
        reader.seek(SeekFrom::Start(pos)).ok()?;
        Some(reader)
    }

    fn line(&mut self, file: usize, pos: u64) -> Option<Vec<u8>> {
        let mut buf = Vec::new();
        self.at(file, pos)?.read_until(b'\n', &mut buf).ok()?;
        Some(buf)
    }

    /// The bytes of `frames` frames of `dir` from `pos`; frames of the other direction and the
    /// output of AI actions between them are not part of the group.
    fn bytes(&mut self, file: usize, pos: u64, dir: Direction, frames: u32) -> Vec<u8> {
        let (mut out, mut left) = (Vec::new(), frames);
        let Some(reader) = self.at(file, pos) else {
            return out;
        };
        let mut buf = Vec::new();
        while left > 0 && out.len() < DETAIL_CHARS * 4 {
            buf.clear();
            if !matches!(reader.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
                break;
            }
            let Ok(frame) = serde_json::from_slice::<LogFrame>(&buf) else {
                continue;
            };
            if frame.dir != dir || frame.ch == Some(SubChannel::Exec) {
                continue;
            }
            left -= 1;
            out.extend(decode_body(&frame.body).ok().flatten().unwrap_or_default());
        }
        out
    }
}

impl Row {
    /// Whether the lowercase `query` is in the row's text, detail, connection or command.
    pub(super) fn matches(&self, query: &str) -> bool {
        [&self.text, &self.detail, &self.connection]
            .iter()
            .any(|s| s.to_lowercase().contains(query))
    }
}

pub(super) fn row(conns: &[String], entry: &Entry, reader: &mut Reader<'_>) -> Row {
    let mut row = Row {
        ms: entry.ms,
        source: entry.source,
        connection: conns[usize::from(entry.conn)].clone(),
        text: String::new(),
        lines: 1,
        detail: String::new(),
        secret: false,
        action: None,
    };
    match &entry.what {
        What::Secret => row.secret = true,
        What::Frames { file, pos, frames } => {
            let dir = if entry.source == Source::Input {
                Direction::Tx
            } else {
                Direction::Rx
            };
            let text = clean(&reader.bytes(*file, *pos, dir, *frames));
            fill(&mut row, &text);
        }
        What::Event { file, pos } => {
            let value = reader
                .line(*file, *pos)
                .and_then(|l| serde_json::from_slice(&l).ok());
            row.text = cap(&event_text(&value.unwrap_or(Value::Null)), TEXT_CHARS);
            row.detail = row.text.clone();
        }
        What::Action(agg) => action(&mut row, agg, reader),
    }
    row
}

/// The first line, the number of lines and the capped whole text.
fn fill(row: &mut Row, text: &str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    row.text = cap(lines.first().copied().unwrap_or_default(), TEXT_CHARS);
    row.lines = u32::try_from(lines.len().max(1)).unwrap_or(u32::MAX);
    row.detail = cap(text.trim_end(), DETAIL_CHARS);
}

fn action(row: &mut Row, agg: &Agg, reader: &mut Reader<'_>) {
    let command = agg
        .proposed
        .and_then(|(file, pos)| reader.line(file, pos))
        .and_then(|l| serde_json::from_slice::<Value>(&l).ok())
        .and_then(|v| {
            v.get("payload")?
                .get("command")?
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default();
    fill(row, &command);
    row.action = Some(ActionRow {
        conversation_id: agg.conversation_id.clone(),
        model: agg.model.clone(),
        risk: agg.risk.clone(),
        verdict: agg.verdict.clone(),
        approver: agg.approver.clone(),
        rule_id: agg.rule_id.clone(),
        exit_code: agg.exit_code,
        status: agg.status.clone(),
        duration_ms: agg.duration_ms,
    });
}

/// `type key=value ...`, with the short scalar fields of the payload.
fn event_text(event: &Value) -> String {
    let mut out = event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_owned();
    if let Some(fields) = event.get("payload").and_then(Value::as_object) {
        for (key, value) in fields {
            let shown = match value {
                Value::String(s) if s.chars().count() <= 60 => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            out.push_str(&format!(" {key}={shown}"));
        }
    }
    out
}

/// Terminal bytes as text: escape sequences and control bytes dropped, a backspace takes back
/// the last character, a carriage return before a line feed is one line break.
fn clean(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => skip_escape(&mut chars),
            '\x08' | '\x7f' => {
                out.pop();
            }
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// After an ESC: a CSI sequence ends at a byte from `@` to `~`, an OSC at BEL or ESC `\`.
fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        Some('[') => {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
        Some(']') => {
            while let Some(c) = chars.next() {
                if c == '\x07' || (c == '\x1b' && chars.next() == Some('\\')) {
                    break;
                }
            }
        }
        _ => {}
    }
}

fn cap(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(chars).collect();
    cut.push('…');
    cut
}
