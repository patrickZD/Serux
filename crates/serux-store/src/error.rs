//! Errors of the store crate. Library crates define their own enum (CLAUDE.md).

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum StoreError {
    /// Neither `SERUX_HOME` nor the user's home directory is set.
    HomeUnavailable,
    /// A session directory name does not follow `<YYYYMMDD-HHMMSS>-<device-slug>-<short-id>`.
    InvalidSessionName(String),
    /// No session directory has that name.
    SessionNotFound(String),
    /// A frame's `data` cannot be turned back into bytes, or a frame cannot be written.
    InvalidFrameData(String),
    /// A line in the middle of a log is not a valid frame. `line` counts from 1.
    CorruptFrame {
        line: usize,
        reason: String,
    },
    /// `events.jsonl` fails hash chain verification at `line` (1-based).
    BrokenChain {
        line: usize,
        reason: String,
    },
    /// An earlier write failed, so the event log refuses further events until
    /// it is reopened. Fails closed so a half-written line is never extended.
    EventLogFailed,
    Io(io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::HomeUnavailable => {
                write!(
                    f,
                    "cannot locate the Serux home: set SERUX_HOME or the user home"
                )
            }
            StoreError::InvalidSessionName(name) => write!(f, "invalid session name {name:?}"),
            StoreError::SessionNotFound(name) => write!(f, "session {name:?} not found"),
            StoreError::BrokenChain { line, reason } => {
                write!(f, "event log breaks at line {line}: {reason}")
            }
            StoreError::EventLogFailed => {
                write!(f, "event log is closed after a write failure, reopen it")
            }
            StoreError::InvalidFrameData(why) => write!(f, "invalid frame data: {why}"),
            StoreError::CorruptFrame { line, reason } => {
                write!(f, "log line {line} is not a valid frame: {reason}")
            }
            StoreError::Io(e) => write!(f, "storage error: {e}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}
