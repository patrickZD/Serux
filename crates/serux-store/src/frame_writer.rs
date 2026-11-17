//! Appends frames to a `conn-<id>.jsonl` file, one line per frame (RL-16).

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use serux_types::frame::{Direction, LogFrame};
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;

use crate::frame_codec::{data_frame, secret_frame};
use crate::StoreError;

/// Offset just after the last newline in the first `len` bytes, or 0 when
/// there is none. Reads backwards in small blocks, so a large log is not loaded.
fn start_of_last_line(file: &mut File, len: u64) -> std::io::Result<u64> {
    let mut block = [0u8; 4096];
    let mut end = len;
    while end > 0 {
        let start = end.saturating_sub(block.len() as u64);
        let n = (end - start) as usize;
        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut block[..n])?;
        if let Some(pos) = block[..n].iter().rposition(|&b| b == b'\n') {
            return Ok(start + pos as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// Writes frames to one log file. There must be only one writer per file.
pub struct FrameWriter {
    file: File,
}

impl FrameWriter {
    /// Open `path` for appending, creating it when missing. A tail that a
    /// crash cut off mid-line is removed first, so the next frame starts on a
    /// line of its own. A complete last line that only lacks its newline is kept.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        // Not append mode: repairing a crashed tail needs `set_len`, which an
        // append-only handle may not be allowed to call on Windows.
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let len = file.metadata()?.len();
        let tail_start = start_of_last_line(&mut file, len)?;
        if tail_start < len {
            file.seek(SeekFrom::Start(tail_start))?;
            let mut tail = Vec::new();
            file.read_to_end(&mut tail)?;
            let whole_frame = std::str::from_utf8(&tail)
                .ok()
                .is_some_and(|t| serde_json::from_str::<LogFrame>(t).is_ok());
            if whole_frame {
                file.seek(SeekFrom::End(0))?;
                file.write_all(b"\n")?;
            } else {
                file.set_len(tail_start)?;
            }
        }
        file.seek(SeekFrom::End(0))?;
        Ok(Self { file })
    }

    /// Record bytes that were written to a link. A plain write becomes a data
    /// frame. A secret becomes a `secret_redacted` frame that holds no data and
    /// no length, so nothing about the credential reaches the log (RL-03, AC-50).
    pub fn write_bytes(
        &mut self,
        dir: Direction,
        ts: OffsetDateTime,
        bytes: &WriteBytes,
    ) -> Result<(), StoreError> {
        // Decide from the variant before touching the bytes, so a secret's
        // content is never passed to the encoder.
        let frame = if bytes.is_secret() {
            secret_frame(dir, ts)
        } else {
            data_frame(dir, ts, bytes.as_slice())
        };
        self.write_frame(&frame)
    }

    /// Write one frame as a single line. The line goes out in one write call
    /// so a crash leaves at most one partial line, at the end.
    pub fn write_frame(&mut self, frame: &LogFrame) -> Result<(), StoreError> {
        let mut line = serde_json::to_string(frame)
            .map_err(|e| StoreError::InvalidFrameData(e.to_string()))?;
        line.push('\n');
        self.file.write_all(line.as_bytes())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{data_frame, read_frames, secret_frame};
    use crate::testutil::TempDir;
    use serux_types::frame::Direction;
    use time::macros::datetime;
    use time::OffsetDateTime;

    fn ts() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05 UTC)
    }

    fn read(path: &Path) -> crate::frame_codec::ReadFrames {
        read_frames(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn creates_the_file_and_writes_one_line_per_frame() {
        let dir = TempDir::new();
        let path = dir.path().join("conn-com-thor-a.jsonl");
        let mut w = FrameWriter::open(&path).unwrap();
        let frames = [
            data_frame(Direction::Rx, ts(), b"login: "),
            secret_frame(Direction::Tx, ts()),
            data_frame(Direction::Rx, ts(), &[0xff, 0x00]),
        ];
        for f in &frames {
            w.write_frame(f).unwrap();
        }

        let text = std::fs::read_to_string(&path).unwrap();

        assert_eq!(text.lines().count(), 3);
        assert!(text.ends_with('\n'));
        assert_eq!(read(&path).frames, frames);
    }

    #[test]
    fn each_frame_is_in_the_file_before_the_writer_is_dropped() {
        let dir = TempDir::new();
        let path = dir.path().join("log.jsonl");
        let mut w = FrameWriter::open(&path).unwrap();
        w.write_frame(&data_frame(Direction::Rx, ts(), b"a"))
            .unwrap();

        assert_eq!(read(&path).frames.len(), 1);
        drop(w);
    }

    #[test]
    fn reopening_appends_after_the_existing_frames() {
        let dir = TempDir::new();
        let path = dir.path().join("log.jsonl");
        FrameWriter::open(&path)
            .unwrap()
            .write_frame(&data_frame(Direction::Rx, ts(), b"one"))
            .unwrap();
        FrameWriter::open(&path)
            .unwrap()
            .write_frame(&data_frame(Direction::Tx, ts(), b"two"))
            .unwrap();

        assert_eq!(read(&path).frames.len(), 2);
    }

    #[test]
    fn reopening_after_a_crash_drops_the_partial_line_and_keeps_the_rest() {
        let dir = TempDir::new();
        let path = dir.path().join("log.jsonl");
        let first = data_frame(Direction::Rx, ts(), b"one");
        let whole = serde_json::to_string(&data_frame(Direction::Rx, ts(), b"lost")).unwrap();
        let mut text = serde_json::to_string(&first).unwrap() + "\n";
        text.push_str(&whole[..whole.len() / 2]);
        std::fs::write(&path, text).unwrap();
        let next = data_frame(Direction::Tx, ts(), b"after");

        let mut w = FrameWriter::open(&path).unwrap();
        w.write_frame(&next).unwrap();

        let got = read(&path);
        assert_eq!(got.frames, vec![first, next]);
        assert!(!got.dropped_partial_tail);
    }

    #[test]
    fn a_complete_last_line_without_newline_is_kept_and_not_glued() {
        let dir = TempDir::new();
        let path = dir.path().join("log.jsonl");
        let first = data_frame(Direction::Rx, ts(), b"one");
        std::fs::write(&path, serde_json::to_string(&first).unwrap()).unwrap();
        let next = data_frame(Direction::Tx, ts(), b"two");

        FrameWriter::open(&path)
            .unwrap()
            .write_frame(&next)
            .unwrap();

        assert_eq!(read(&path).frames, vec![first, next]);
    }

    #[test]
    fn a_log_that_is_only_a_partial_line_becomes_empty() {
        let dir = TempDir::new();
        let path = dir.path().join("log.jsonl");
        std::fs::write(&path, "{\"v\":1,\"ts\":").unwrap();

        FrameWriter::open(&path).unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn open_fails_with_an_error_when_the_folder_is_missing() {
        let dir = TempDir::new();
        let path = dir.path().join("no-such-folder").join("log.jsonl");

        assert!(matches!(FrameWriter::open(&path), Err(StoreError::Io(_))));
    }
}

#[cfg(test)]
mod secret_tests {
    use super::*;
    use crate::events::{EventDraft, EventWriter};
    use crate::meta::{
        write_meta, ConnectionConfig, ConnectionSnapshot, CredentialRef, DeviceSnapshot,
        SessionMeta, SCHEMA_VERSION,
    };
    use crate::testutil::TempDir;
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;
    use serux_types::event::{Actor, EventType};
    use serux_types::ids::{DeviceId, SessionId};
    use time::macros::datetime;

    const CANARY: &str = "CANARY-p4ssw0rd-9f3a";

    fn ts() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05 UTC)
    }

    fn read_lines(path: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn secret_write_becomes_one_frame_with_only_kind_dir_ts_and_v() {
        let dir = TempDir::new();
        let path = dir.path().join("conn.jsonl");
        let mut w = FrameWriter::open(&path).unwrap();
        w.write_bytes(
            Direction::Tx,
            ts(),
            &WriteBytes::secret(CANARY.as_bytes().to_vec()),
        )
        .unwrap();

        let lines = read_lines(&path);

        assert_eq!(lines.len(), 1);
        let mut keys: Vec<_> = lines[0].as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["dir", "kind", "ts", "v"]);
        assert_eq!(lines[0]["kind"], "secret_redacted");
        assert_eq!(lines[0]["dir"], "tx");
    }

    #[test]
    fn secret_frames_are_identical_whatever_the_secret_length() {
        let dir = TempDir::new();
        let a = dir.path().join("a.jsonl");
        let b = dir.path().join("b.jsonl");
        FrameWriter::open(&a)
            .unwrap()
            .write_bytes(Direction::Tx, ts(), &WriteBytes::secret(b"x".to_vec()))
            .unwrap();
        FrameWriter::open(&b)
            .unwrap()
            .write_bytes(Direction::Tx, ts(), &WriteBytes::secret(vec![b'y'; 500]))
            .unwrap();

        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    }

    #[test]
    fn plain_write_still_becomes_a_data_frame() {
        let dir = TempDir::new();
        let path = dir.path().join("conn.jsonl");
        FrameWriter::open(&path)
            .unwrap()
            .write_bytes(Direction::Tx, ts(), &WriteBytes::Plain(b"ls\n".to_vec()))
            .unwrap();

        let lines = read_lines(&path);

        assert_eq!(lines[0]["kind"], "data");
        assert_eq!(lines[0]["data"], "ls\n");
    }

    /// AC-50 (storage part): run a login with a canary password through every
    /// writer and search each file in the session directory for it.
    #[test]
    fn secret_canary_is_absent_from_every_file_in_the_session_directory() {
        let dir = TempDir::new();
        let session = SessionId::new("a1b2c3").unwrap();
        let secret = WriteBytes::secret(CANARY.as_bytes().to_vec());

        let mut frames = FrameWriter::open(&dir.path().join("conn-ssh-thor-a.jsonl")).unwrap();
        frames
            .write_bytes(
                Direction::Rx,
                ts(),
                &WriteBytes::Plain(b"Password: ".to_vec()),
            )
            .unwrap();
        frames.write_bytes(Direction::Tx, ts(), &secret).unwrap();
        frames
            .write_bytes(
                Direction::Rx,
                ts(),
                &WriteBytes::Plain(b"\r\nLast login\r\n".to_vec()),
            )
            .unwrap();

        let mut events =
            EventWriter::open(&dir.path().join("events.jsonl"), session.clone()).unwrap();
        events
            .append(EventDraft {
                ts: ts(),
                event_type: EventType::CredentialFilled,
                actor: Actor::System,
                connection_id: Some("ssh:thor-a".parse().unwrap()),
                action_id: None,
                payload: serde_json::json!({ "credential_ref": "cred://thor-a/ssh-login" }),
            })
            .unwrap();

        write_meta(
            dir.path(),
            &SessionMeta {
                schema_version: SCHEMA_VERSION,
                serux_version: "0.1.0".into(),
                session_id: session,
                started_at: ts(),
                device: DeviceSnapshot {
                    id: DeviceId::new("thor-a").unwrap(),
                    name: "Thor A".into(),
                    model_no: None,
                    software_version: None,
                    tags: vec![],
                },
                connections: vec![ConnectionSnapshot {
                    id: "ssh:thor-a".parse().unwrap(),
                    display_name: "10.0.0.5".into(),
                    config: ConnectionConfig::Ssh {
                        host: "10.0.0.5".into(),
                        port: 22,
                        user: "nvidia".into(),
                        auth: "password".into(),
                    },
                    credential_ref: Some(CredentialRef::parse("cred://thor-a/ssh-login").unwrap()),
                }],
            },
        )
        .unwrap();

        // Search for the secret as plain text, as base64 and as hex.
        let hex: String = CANARY.bytes().map(|b| format!("{b:02x}")).collect();
        let needles = [CANARY.to_owned(), STANDARD.encode(CANARY), hex];
        let mut searched = 0;
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            searched += 1;
            for needle in &needles {
                assert!(
                    !text.contains(needle.as_str()),
                    "found {needle} in a session file"
                );
            }
        }
        assert_eq!(
            searched, 3,
            "conn log, events and meta must all have been searched"
        );
    }
}
