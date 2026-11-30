//! Append-only `events.jsonl` with a hash chain (ADR-0012, RL-10).
//!
//! A failed write is returned to the caller and closes the writer. The caller
//! turns that into the RL-10 behaviour: AI actions are refused, the terminal
//! keeps working.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serux_types::event::{Actor, AuditEvent, EventType};
use serux_types::ids::{ConnectionId, SessionId};
use time::OffsetDateTime;

use crate::hash_chain::{line_hash, verify, GENESIS_HASH};
use crate::StoreError;

/// What the caller supplies. `seq`, `session_id` and `prev_hash` are filled in
/// by the writer so a caller cannot get them wrong.
#[derive(Debug, Clone)]
pub struct EventDraft {
    pub ts: OffsetDateTime,
    pub event_type: EventType,
    pub actor: Actor,
    pub connection_id: Option<ConnectionId>,
    pub action_id: Option<String>,
    /// Details of the event. Must never hold credentials (RL-03).
    pub payload: serde_json::Value,
}

pub struct EventWriter<W: Write> {
    sink: W,
    session_id: SessionId,
    next_seq: u64,
    prev_hash: String,
    failed: bool,
}

impl EventWriter<File> {
    /// Open `path`, creating it when missing. An existing log is verified
    /// first and the chain continues from its last line. A crash-cut last line
    /// is dropped. A log whose chain is broken is refused.
    pub fn open(path: &Path, session_id: SessionId) -> Result<Self, StoreError> {
        // Not append mode: dropping a crash-cut tail needs `set_len`.
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;

        // Everything is checked in memory first, so a refused log is left
        // exactly as found.
        let keep = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let (head, tail) = bytes.split_at(keep);
        let mut text = String::from_utf8(head.to_vec())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut tail_is_whole_event = false;
        if let Ok(last) = std::str::from_utf8(tail) {
            if !last.is_empty() && serde_json::from_str::<AuditEvent>(last).is_ok() {
                text.push_str(last);
                text.push('\n');
                tail_is_whole_event = true;
            }
        }
        verify(&text).map_err(|b| StoreError::BrokenChain {
            line: b.line,
            reason: format!("{:?}", b.reason),
        })?;
        let (next_seq, prev_hash) = resume_point(&text, &session_id)?;

        if tail_is_whole_event {
            file.seek(SeekFrom::End(0))?;
            file.write_all(b"\n")?;
        } else if keep < bytes.len() {
            file.set_len(keep as u64)?;
        }
        file.seek(SeekFrom::End(0))?;
        Ok(Self::from_parts(file, session_id, next_seq, prev_hash))
    }
}

impl<W: Write> EventWriter<W> {
    /// Start a chain on `sink` that already holds events up to `next_seq - 1`
    /// whose last line hashes to `prev_hash`.
    pub fn from_parts(sink: W, session_id: SessionId, next_seq: u64, prev_hash: String) -> Self {
        Self {
            sink,
            session_id,
            next_seq,
            prev_hash,
            failed: false,
        }
    }

    /// Append one event and return it as written.
    pub fn append(&mut self, draft: EventDraft) -> Result<AuditEvent, StoreError> {
        if self.failed {
            return Err(StoreError::EventLogFailed);
        }
        let event = AuditEvent {
            seq: self.next_seq,
            ts: draft.ts,
            session_id: self.session_id.clone(),
            event_type: draft.event_type,
            actor: draft.actor,
            connection_id: draft.connection_id,
            action_id: draft.action_id,
            payload: draft.payload,
            prev_hash: self.prev_hash.clone(),
        };
        let line = serde_json::to_string(&event)
            .map_err(|e| StoreError::InvalidFrameData(e.to_string()))?;
        let mut out = line.clone();
        out.push('\n');
        // One write call, so a crash leaves at most one partial line at the end.
        if let Err(e) = self
            .sink
            .write_all(out.as_bytes())
            .and_then(|()| self.sink.flush())
        {
            // A partial line may be on disk. Refuse more events until reopen,
            // which drops that tail (RL-10).
            self.failed = true;
            return Err(e.into());
        }
        self.next_seq += 1;
        self.prev_hash = line_hash(&line);
        Ok(event)
    }
}

/// `seq` and `prev_hash` for the next event of a verified log, and a check
/// that every event belongs to `session_id`.
fn resume_point(text: &str, session_id: &SessionId) -> Result<(u64, String), StoreError> {
    let mut next = (0, GENESIS_HASH.to_owned());
    for (index, line) in text.lines().enumerate() {
        let event: AuditEvent =
            serde_json::from_str(line).map_err(|e| StoreError::BrokenChain {
                line: index + 1,
                reason: e.to_string(),
            })?;
        if &event.session_id != session_id {
            return Err(StoreError::BrokenChain {
                line: index + 1,
                reason: format!("event belongs to session {}", event.session_id),
            });
        }
        next = (event.seq + 1, line_hash(line));
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash_chain::{verify, GENESIS_HASH};
    use crate::testutil::TempDir;
    use std::io;
    use time::macros::datetime;

    fn sid() -> SessionId {
        SessionId::new("a1b2c3").unwrap()
    }

    fn draft(event_type: EventType) -> EventDraft {
        EventDraft {
            ts: datetime!(2026-11-17 13:04:05 UTC),
            event_type,
            actor: Actor::System,
            connection_id: Some("com:thor-a".parse().unwrap()),
            action_id: None,
            payload: serde_json::json!({}),
        }
    }

    /// A sink that accepts `ok_writes` calls and then fails like a full disk.
    struct FullDisk {
        ok_writes: usize,
        written: Vec<u8>,
    }

    impl Write for FullDisk {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.ok_writes == 0 {
                return Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"));
            }
            self.ok_writes -= 1;
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn first_event_is_seq_zero_anchored_to_genesis() {
        let mut w = EventWriter::from_parts(Vec::new(), sid(), 0, GENESIS_HASH.to_owned());
        let e = w.append(draft(EventType::SessionStarted)).unwrap();

        assert_eq!(e.seq, 0);
        assert_eq!(e.prev_hash, GENESIS_HASH);
        assert_eq!(e.session_id, sid());
    }

    #[test]
    fn appended_events_form_a_verifiable_chain_with_rising_seq() {
        let mut buf = Vec::new();
        {
            let mut w = EventWriter::from_parts(&mut buf, sid(), 0, GENESIS_HASH.to_owned());
            for t in [
                EventType::SessionStarted,
                EventType::ConnectionState,
                EventType::LogGap,
                EventType::CredentialFilled,
                EventType::SessionEnded,
            ] {
                w.append(draft(t)).unwrap();
            }
        }
        let text = String::from_utf8(buf).unwrap();

        assert_eq!(text.lines().count(), 5);
        assert!(text.ends_with('\n'));
        assert_eq!(verify(&text), Ok(()));
        let seqs: Vec<u64> = text
            .lines()
            .map(|l| serde_json::from_str::<AuditEvent>(l).unwrap().seq)
            .collect();
        assert_eq!(seqs, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_write_failure_is_returned_and_the_writer_then_refuses_events() {
        let sink = FullDisk {
            ok_writes: 1,
            written: Vec::new(),
        };
        let mut w = EventWriter::from_parts(sink, sid(), 0, GENESIS_HASH.to_owned());
        w.append(draft(EventType::SessionStarted)).unwrap();

        let err = w.append(draft(EventType::ConnectionState)).unwrap_err();
        assert!(matches!(err, StoreError::Io(_)), "{err}");

        // Fails closed: no further events, even if the disk recovers.
        assert!(matches!(
            w.append(draft(EventType::ConnectionState)),
            Err(StoreError::EventLogFailed)
        ));
    }

    #[test]
    fn a_failed_write_does_not_advance_the_chain() {
        let sink = FullDisk {
            ok_writes: 0,
            written: Vec::new(),
        };
        let mut w = EventWriter::from_parts(sink, sid(), 0, GENESIS_HASH.to_owned());

        assert!(w.append(draft(EventType::SessionStarted)).is_err());
        assert_eq!(w.next_seq, 0);
        assert_eq!(w.prev_hash, GENESIS_HASH);
    }

    #[test]
    fn open_creates_the_file_and_reopen_continues_the_chain() {
        let dir = TempDir::new();
        let path = dir.path().join("events.jsonl");
        {
            let mut w = EventWriter::open(&path, sid()).unwrap();
            w.append(draft(EventType::SessionStarted)).unwrap();
            w.append(draft(EventType::ConnectionState)).unwrap();
        }
        let mut w = EventWriter::open(&path, sid()).unwrap();
        let e = w.append(draft(EventType::SessionEnded)).unwrap();

        assert_eq!(e.seq, 2);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert_eq!(verify(&text), Ok(()));
    }

    #[test]
    fn reopen_drops_a_crash_cut_last_line_and_keeps_the_chain_sound() {
        let dir = TempDir::new();
        let path = dir.path().join("events.jsonl");
        {
            let mut w = EventWriter::open(&path, sid()).unwrap();
            w.append(draft(EventType::SessionStarted)).unwrap();
            w.append(draft(EventType::ConnectionState)).unwrap();
        }
        let whole = std::fs::read_to_string(&path).unwrap();
        let cut = &whole[..whole.len() - 20];
        std::fs::write(&path, cut).unwrap();

        let mut w = EventWriter::open(&path, sid()).unwrap();
        let e = w.append(draft(EventType::SessionEnded)).unwrap();

        assert_eq!(e.seq, 1, "the cut event is gone, so its seq is reused");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert_eq!(verify(&text), Ok(()));
    }

    #[test]
    fn open_refuses_a_log_whose_chain_is_broken() {
        let dir = TempDir::new();
        let path = dir.path().join("events.jsonl");
        {
            let mut w = EventWriter::open(&path, sid()).unwrap();
            for _ in 0..3 {
                w.append(draft(EventType::ConnectionState)).unwrap();
            }
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.remove(1);
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();

        match EventWriter::open(&path, sid()) {
            Err(StoreError::BrokenChain { line, .. }) => assert_eq!(line, 2),
            Err(other) => panic!("expected BrokenChain, got {other}"),
            Ok(_) => panic!("a broken log must not be reopened for writing"),
        }
        // The damaged file is left exactly as found, for inspection.
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            lines.join("\n") + "\n"
        );
    }

    #[test]
    fn open_rejects_events_that_belong_to_another_session() {
        let dir = TempDir::new();
        let path = dir.path().join("events.jsonl");
        EventWriter::open(&path, sid())
            .unwrap()
            .append(draft(EventType::SessionStarted))
            .unwrap();

        let other = SessionId::new("zzzzzz").unwrap();

        assert!(matches!(
            EventWriter::open(&path, other),
            Err(StoreError::BrokenChain { .. })
        ));
    }

    #[test]
    fn open_fails_with_io_error_when_the_folder_is_missing() {
        let dir = TempDir::new();
        let path = dir.path().join("missing").join("events.jsonl");

        assert!(matches!(
            EventWriter::open(&path, sid()),
            Err(StoreError::Io(_))
        ));
    }

    #[test]
    fn payload_is_stored_as_given() {
        let mut w = EventWriter::from_parts(Vec::new(), sid(), 0, GENESIS_HASH.to_owned());
        let mut d = draft(EventType::LogGap);
        d.payload = serde_json::json!({ "dropped_bytes": 4096 });

        assert_eq!(w.append(d).unwrap().payload["dropped_bytes"], 4096);
    }

    #[test]
    fn an_event_without_conversation_id_still_verifies_and_reads() {
        let mut buf = Vec::new();
        {
            let mut w = EventWriter::from_parts(&mut buf, sid(), 0, GENESIS_HASH.to_owned());
            let mut old = draft(EventType::ActionProposed);
            old.payload = serde_json::json!({ "command": "uname" });
            w.append(old).unwrap();
            let mut tagged = draft(EventType::ActionStarted);
            tagged.payload = serde_json::json!({ "conversation_id": "conv-1" });
            w.append(tagged).unwrap();
        }
        let text = String::from_utf8(buf).unwrap();

        assert_eq!(verify(&text), Ok(()));
        let read: Vec<AuditEvent> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(read[0].payload.get("conversation_id").is_none());
        assert_eq!(read[1].payload["conversation_id"], "conv-1");
    }
}
