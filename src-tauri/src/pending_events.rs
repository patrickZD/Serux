//! On-disk queue for audit events that have no session to go into yet
//! (DESIGN.md 4.13, `pending-events.jsonl`).
//!
//! One JSON object per line: `device`, `ts` (RFC 3339), `event_type`, `actor`,
//! `payload`. The payload only holds category names or "word added/removed",
//! never a custom word or a credential. Lines are appended and fsynced before
//! the caller acknowledges the change; the file is rewritten (tmp file, fsync,
//! rename) only after the events were written to a session.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serux_types::event::{Actor, EventType};
use time::OffsetDateTime;

use crate::audit_queue::AuditEntry;

/// File name inside the Serux home, next to `devices.json`.
pub const PENDING_FILE: &str = "pending-events.jsonl";

#[derive(Serialize, Deserialize)]
struct Line {
    device: String,
    #[serde(with = "time::serde::rfc3339")]
    ts: OffsetDateTime,
    event_type: EventType,
    actor: Actor,
    payload: serde_json::Value,
}

impl Line {
    fn new(device: &str, e: &AuditEntry) -> Self {
        Line {
            device: device.to_owned(),
            ts: e.ts,
            event_type: e.event_type,
            actor: e.actor,
            payload: e.payload.clone(),
        }
    }
}

/// One queued event and the device whose setting it records. The queue keeps
/// the order in which the events happened, across devices.
#[derive(Debug, Clone)]
pub struct Queued {
    pub device: String,
    pub entry: AuditEntry,
}

/// The queue file. Cheap to construct; every method touches the disk.
#[derive(Debug, Clone)]
pub struct PendingFile {
    path: PathBuf,
}

impl PendingFile {
    pub fn in_home(home: &Path) -> Self {
        PendingFile {
            path: home.join(PENDING_FILE),
        }
    }

    /// Read the queue back. A missing file is an empty queue. A line that
    /// cannot be parsed is an error: skipping it would drop an audit event.
    pub fn load(&self) -> io::Result<Vec<Queued>> {
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut out = Vec::new();
        for (i, raw) in text.lines().enumerate().filter(|(_, l)| !l.is_empty()) {
            let line: Line = serde_json::from_str(raw).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{PENDING_FILE} line {}: {e}", i + 1),
                )
            })?;
            out.push(Queued {
                device: line.device,
                entry: AuditEntry {
                    ts: line.ts,
                    event_type: line.event_type,
                    actor: line.actor,
                    payload: line.payload,
                },
            });
        }
        Ok(out)
    }

    /// Append one event and fsync before returning.
    pub fn append(&self, device: &str, entry: &AuditEntry) -> io::Result<()> {
        let mut text =
            serde_json::to_string(&Line::new(device, entry)).map_err(io::Error::other)?;
        text.push('\n');
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    }

    /// Replace the file with exactly `queue`. An empty queue removes the file.
    pub fn rewrite(&self, queue: &[Queued]) -> io::Result<()> {
        if queue.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let tmp = self.path.with_extension("jsonl.tmp");
        let mut f = File::create(&tmp)?;
        for q in queue {
            let mut text =
                serde_json::to_string(&Line::new(&q.device, &q.entry)).map_err(io::Error::other)?;
            text.push('\n');
            f.write_all(text.as_bytes())?;
        }
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &self.path)
    }
}
