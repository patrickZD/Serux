//! Why a serial port could not be opened or used, in terms a user can act on.
//!
//! `serialport` reports failures coarsely, and not the same way on each
//! platform. On Linux it tells a busy port (EBUSY), a missing one (ENOENT) and a
//! refused one (EACCES) apart. On Windows all three come back as one `NoDevice`.
//! This type keeps that difference visible instead of guessing: an error that
//! cannot be told apart is `Unavailable`, whose message lists the three
//! possible causes.

use std::fmt;
use std::io;

/// An open or I/O failure on a serial port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SerialError {
    /// Another program holds the port.
    InUse,
    /// The operating system refused access to the port.
    PermissionDenied,
    /// The port does not exist, or it went away while open (cable pulled).
    Gone,
    /// The port cannot be used, and the platform does not say which of "in
    /// use", "access denied" and "not there" it is. Windows reports all three
    /// this way.
    Unavailable,
    /// The settings were refused (for example a baud rate the driver cannot do).
    InvalidSetting(String),
    /// Anything else. The text is the operating system's own description.
    Other(String),
}

impl fmt::Display for SerialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SerialError::InUse => write!(f, "the port is in use by another program"),
            SerialError::PermissionDenied => write!(f, "access to the port was denied"),
            SerialError::Gone => write!(f, "the port does not exist or was disconnected"),
            SerialError::Unavailable => write!(
                f,
                "the port cannot be opened: it may be in use by another program, \
                 access may be denied, or it may not exist"
            ),
            SerialError::InvalidSetting(why) => write!(f, "invalid serial setting: {why}"),
            SerialError::Other(why) => write!(f, "serial port error: {why}"),
        }
    }
}

impl std::error::Error for SerialError {}

/// What an I/O failure on an open port means.
pub fn from_io(kind: io::ErrorKind, description: &str) -> SerialError {
    match kind {
        io::ErrorKind::NotFound | io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof => {
            SerialError::Gone
        }
        io::ErrorKind::PermissionDenied => SerialError::PermissionDenied,
        _ => SerialError::Other(description.to_owned()),
    }
}

/// True for the failures a read loop treats as "nothing arrived yet".
pub fn is_idle(kind: io::ErrorKind) -> bool {
    matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
}

/// What a failure to open a port means. `kind` is the crate's own category.
pub fn from_open(kind: OpenFailure, description: &str) -> SerialError {
    match kind {
        OpenFailure::NoDevice => {
            // Linux keeps the errno text for EBUSY, so "busy" is a real signal
            // there. Windows says nothing more than "no device", so without the
            // word the cause stays open instead of being guessed.
            if description.to_lowercase().contains("busy") {
                SerialError::InUse
            } else {
                SerialError::Unavailable
            }
        }
        OpenFailure::InvalidInput => SerialError::InvalidSetting(description.to_owned()),
        OpenFailure::Io(io_kind) => match from_io(io_kind, description) {
            // Only the access and presence cases are meaningful on open. A
            // broken pipe or end of file cannot happen before the port exists.
            e @ (SerialError::PermissionDenied | SerialError::Gone) => e,
            _ => SerialError::Other(description.to_owned()),
        },
        OpenFailure::Unknown => SerialError::Other(description.to_owned()),
    }
}

/// The categories `serialport` reports, copied here so the mapping can be
/// tested without a port and without naming the crate in the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenFailure {
    NoDevice,
    InvalidInput,
    Io(io::ErrorKind),
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_permission_error_is_reported_as_denied() {
        assert_eq!(
            from_open(
                OpenFailure::Io(io::ErrorKind::PermissionDenied),
                "Permission denied"
            ),
            SerialError::PermissionDenied
        );
    }

    #[test]
    fn a_missing_path_is_reported_as_gone() {
        assert_eq!(
            from_open(
                OpenFailure::Io(io::ErrorKind::NotFound),
                "No such file or directory"
            ),
            SerialError::Gone
        );
    }

    #[test]
    fn nodevice_alone_is_unavailable_because_windows_reports_three_causes_this_way() {
        // Windows maps FILE_NOT_FOUND, PATH_NOT_FOUND and ACCESS_DENIED to the
        // same NoDevice. Calling it "in use" would be a guess, and a wrong one
        // when the port is merely absent.
        assert_eq!(
            from_open(OpenFailure::NoDevice, "Access is denied."),
            SerialError::Unavailable
        );
    }

    #[test]
    fn nodevice_on_linux_with_a_busy_description_is_in_use() {
        // The Linux backend maps EBUSY to NoDevice and keeps the errno text.
        assert_eq!(
            from_open(OpenFailure::NoDevice, "Device or resource busy"),
            SerialError::InUse
        );
    }

    #[test]
    fn the_busy_text_is_matched_without_regard_to_case() {
        assert_eq!(
            from_open(OpenFailure::NoDevice, "DEVICE OR RESOURCE BUSY"),
            SerialError::InUse
        );
    }

    #[test]
    fn invalid_input_carries_the_reason() {
        assert_eq!(
            from_open(OpenFailure::InvalidInput, "Invalid baud rate"),
            SerialError::InvalidSetting("Invalid baud rate".into())
        );
    }

    #[test]
    fn other_failures_keep_the_operating_systems_text() {
        assert_eq!(
            from_open(OpenFailure::Unknown, "weird"),
            SerialError::Other("weird".into())
        );
        assert_eq!(
            from_open(OpenFailure::Io(io::ErrorKind::TimedOut), "slow"),
            SerialError::Other("slow".into())
        );
    }

    #[test]
    fn a_read_that_fails_with_not_found_or_broken_pipe_means_the_port_is_gone() {
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::BrokenPipe,
            io::ErrorKind::UnexpectedEof,
        ] {
            assert_eq!(from_io(kind, "x"), SerialError::Gone, "{kind:?}");
        }
    }

    #[test]
    fn an_io_permission_failure_is_denied_not_gone() {
        assert_eq!(
            from_io(io::ErrorKind::PermissionDenied, "x"),
            SerialError::PermissionDenied
        );
    }

    #[test]
    fn a_read_timeout_is_not_an_error_the_caller_should_see() {
        // The read loop wakes up on TimedOut to check whether it should stop.
        // It is not a failure, so it has no `SerialError` and must not be mapped
        // to one by accident.
        assert_eq!(
            from_io(io::ErrorKind::TimedOut, "t"),
            SerialError::Other("t".into())
        );
        assert!(is_idle(io::ErrorKind::TimedOut));
        assert!(is_idle(io::ErrorKind::WouldBlock));
        assert!(!is_idle(io::ErrorKind::NotFound));
    }

    #[test]
    fn every_message_is_readable_and_none_is_empty() {
        for e in [
            SerialError::InUse,
            SerialError::PermissionDenied,
            SerialError::Gone,
            SerialError::Unavailable,
            SerialError::InvalidSetting("x".into()),
            SerialError::Other("y".into()),
        ] {
            assert!(e.to_string().len() > 10, "{e:?}");
        }
    }

    #[test]
    fn the_unavailable_message_names_all_three_causes() {
        let text = SerialError::Unavailable.to_string();

        assert!(text.contains("in use") && text.contains("denied") && text.contains("not exist"));
    }
}
