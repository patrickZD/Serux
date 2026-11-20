//! Why an SSH connection could not be made or ended (F-SSH-03, T29).
//!
//! The texts are for the user, so they name the cause and carry no host key,
//! password or path. `Display` of `Other` keeps the library's own description,
//! which is written for operators and never contains credentials.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshError {
    /// The address could not be reached: nothing is listening, the host is
    /// down, or the network refused the connection. The text is the system's.
    Unreachable(String),
    /// The server did not answer within the time allowed.
    TimedOut,
    /// The server and Serux could not agree on how to talk: no common key
    /// exchange, cipher or host key type.
    Protocol(String),
    /// The server refused the credentials. Tried once, never retried with
    /// another method or credential (F-CRED-03).
    AuthFailed,
    /// The FAE declined to trust a host whose key was not on record (F-SSH-02).
    HostKeyRejected,
    /// The host's key differs from the one on record, and the FAE did not
    /// accept the new one (RL-07, AC-11). No credential was sent.
    HostKeyChanged,
    /// The settings are not usable, for example a window of zero size.
    InvalidSetting(String),
    /// The connection was closed by the server or lost.
    Disconnected,
    /// The network setting does not allow connecting to this target (RL-13,
    /// RL-24). Nothing was sent. The reason names no target.
    NotPermitted(serux_network::DenyReason),
    /// Anything else, with the library's description.
    Other(String),
}

impl fmt::Display for SshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SshError::Unreachable(why) => write!(f, "cannot reach the server: {why}"),
            SshError::TimedOut => write!(f, "the server did not answer in time"),
            SshError::Protocol(why) => write!(f, "cannot agree on a secure connection: {why}"),
            SshError::AuthFailed => write!(f, "the server refused the credentials"),
            SshError::HostKeyRejected => write!(f, "the host key was not trusted"),
            SshError::HostKeyChanged => {
                write!(f, "the host key changed and the new one was not accepted")
            }
            SshError::InvalidSetting(why) => write!(f, "invalid SSH setting: {why}"),
            SshError::Disconnected => write!(f, "the connection was closed"),
            SshError::NotPermitted(_) => {
                write!(
                    f,
                    "the network settings do not allow connecting to this address"
                )
            }
            SshError::Other(why) => write!(f, "SSH error: {why}"),
        }
    }
}

impl std::error::Error for SshError {}
