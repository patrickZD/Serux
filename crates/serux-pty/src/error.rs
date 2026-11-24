//! Errors of the local terminal PTY (DESIGN.md 4.17.2).
//!
//! The text carries the program name and the system's reason, nothing else:
//! no environment variables, no working directory beyond what the caller gave.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyError {
    /// The pseudo terminal could not be created.
    Open(String),
    /// The program could not be started: missing, not executable, refused.
    Spawn { program: String, reason: String },
    /// The window size could not be applied.
    Resize(String),
    /// A read or write on the terminal failed.
    Io(String),
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PtyError::Open(why) => write!(f, "cannot open a pseudo terminal: {why}"),
            PtyError::Spawn { program, reason } => {
                write!(f, "cannot start `{program}`: {reason}")
            }
            PtyError::Resize(why) => write!(f, "cannot resize the terminal: {why}"),
            PtyError::Io(why) => write!(f, "terminal I/O failed: {why}"),
        }
    }
}

impl std::error::Error for PtyError {}
