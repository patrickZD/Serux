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
    /// A credential reference is not `cred://<device_id>/<name>`.
    InvalidCredentialRef(String),
    /// A document was written by a newer Serux than this one can read.
    UnsupportedSchema {
        file: String,
        found: u32,
        supported: u32,
    },
    /// `meta.json` is not valid JSON or is missing a required field.
    InvalidMeta(String),
    /// A versioned JSON document (`devices.json`, `tags.json`) is not valid.
    InvalidDocument {
        file: String,
        why: String,
    },
    /// The input for a device or tag was refused. The message names the field.
    InvalidInput(String),
    /// No device or tag has that id.
    NotFound(String),
    /// An earlier write failed, so the event log refuses further events until
    /// it is reopened. Fails closed so a half-written line is never extended.
    EventLogFailed,
    /// A `chat.jsonl` line holds a device credential value, so it was not
    /// written (RL-03, RL-08). The message never repeats the value.
    ChatLineHoldsCredential,
    /// The system credential store refused or failed. The text is the
    /// platform's and never holds a credential.
    Credential(String),
    /// A record search pattern was refused (DESIGN.md 4.14.7). Carries only the
    /// kind, never the regex engine's text, which would echo the pattern.
    InvalidPattern(PatternProblem),
    /// A record search was stopped by its caller before it finished.
    SearchCancelled,
    Io(io::Error),
}

/// Why a record search pattern was refused. `code` is the stable string the
/// window maps to a localized sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternProblem {
    /// Not a valid regular expression.
    Syntax,
    /// Longer than the most a pattern may be.
    TooLong,
    /// Compiles to a program over the size limit.
    TooComplex,
}

impl PatternProblem {
    pub fn code(self) -> &'static str {
        match self {
            PatternProblem::Syntax => "pattern_invalid",
            PatternProblem::TooLong => "pattern_too_long",
            PatternProblem::TooComplex => "pattern_too_complex",
        }
    }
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
            StoreError::InvalidCredentialRef(text) => {
                write!(
                    f,
                    "credential reference {text:?} must look like cred://<device>/<name>"
                )
            }
            StoreError::UnsupportedSchema {
                file,
                found,
                supported,
            } => {
                write!(
                    f,
                    "{file} has schema_version {found}, this Serux reads up to {supported}"
                )
            }
            StoreError::InvalidMeta(why) => write!(f, "invalid meta.json: {why}"),
            StoreError::InvalidDocument { file, why } => write!(f, "invalid {file}: {why}"),
            StoreError::InvalidInput(why) => write!(f, "invalid input: {why}"),
            StoreError::NotFound(what) => write!(f, "{what} not found"),
            StoreError::BrokenChain { line, reason } => {
                write!(f, "event log breaks at line {line}: {reason}")
            }
            StoreError::EventLogFailed => {
                write!(f, "event log is closed after a write failure, reopen it")
            }
            StoreError::ChatLineHoldsCredential => {
                write!(f, "chat line refused: it holds a credential value")
            }
            StoreError::InvalidFrameData(why) => write!(f, "invalid frame data: {why}"),
            StoreError::CorruptFrame { line, reason } => {
                write!(f, "log line {line} is not a valid frame: {reason}")
            }
            StoreError::Credential(why) => write!(f, "credential store: {why}"),
            StoreError::InvalidPattern(p) => write!(f, "search pattern refused: {}", p.code()),
            StoreError::SearchCancelled => write!(f, "search cancelled"),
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
