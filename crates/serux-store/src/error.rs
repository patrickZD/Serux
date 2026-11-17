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
