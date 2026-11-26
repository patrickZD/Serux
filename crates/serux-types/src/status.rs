//! Connection status shown to the user and written to the audit log
//! (F-DEV-03, DESIGN.md 4.4). One enum for serial and SSH, so the UI and the
//! `connection.state` event use the same five words.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    /// A serial port went away and is being waited for. SSH never uses this:
    /// an SSH link that drops is `Disconnected` and waits for a person (F-SSH-05).
    Reconnecting,
    Error,
}

impl ConnectionStatus {
    /// The text written to `events.jsonl` and sent to the UI.
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectionStatus::Disconnected => "disconnected",
            ConnectionStatus::Connecting => "connecting",
            ConnectionStatus::Connected => "connected",
            ConnectionStatus::Reconnecting => "reconnecting",
            ConnectionStatus::Error => "error",
        }
    }
}

/// The state of an AI action (DESIGN.md 3.5). The same words go to the audit log,
/// the window and the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Proposed,
    AwaitingApproval,
    Denied,
    Rejected,
    Queued,
    Running,
    /// An end signal was seen and the exit code is 0. The only state shown green.
    Succeeded,
    /// An end signal was seen and the exit code is not 0, or authentication failed.
    Failed,
    /// An end signal was seen, but this console cannot give an exit code.
    Completed,
    /// The time ran out with no end signal.
    TimedOut,
    /// Stopped or taken over before any byte was sent.
    Cancelled,
    /// Bytes were sent, then the result could not be confirmed.
    Unknown,
}

impl ActionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::AwaitingApproval => "awaiting_approval",
            Self::Denied => "denied",
            Self::Rejected => "rejected",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Completed => "completed",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_twelve_action_states_use_the_names_of_the_design() {
        let all = [
            (ActionStatus::Proposed, "proposed"),
            (ActionStatus::AwaitingApproval, "awaiting_approval"),
            (ActionStatus::Denied, "denied"),
            (ActionStatus::Rejected, "rejected"),
            (ActionStatus::Queued, "queued"),
            (ActionStatus::Running, "running"),
            (ActionStatus::Succeeded, "succeeded"),
            (ActionStatus::Failed, "failed"),
            (ActionStatus::Completed, "completed"),
            (ActionStatus::TimedOut, "timed_out"),
            (ActionStatus::Cancelled, "cancelled"),
            (ActionStatus::Unknown, "unknown"),
        ];
        for (status, name) in all {
            assert_eq!(status.as_str(), name);
            assert_eq!(
                serde_json::to_string(&status).unwrap(),
                format!("\"{name}\"")
            );
        }
    }

    #[test]
    fn the_five_states_have_the_names_the_requirement_gives() {
        let all = [
            (ConnectionStatus::Disconnected, "disconnected"),
            (ConnectionStatus::Connecting, "connecting"),
            (ConnectionStatus::Connected, "connected"),
            (ConnectionStatus::Reconnecting, "reconnecting"),
            (ConnectionStatus::Error, "error"),
        ];
        for (status, name) in all {
            assert_eq!(status.as_str(), name);
            assert_eq!(serde_json::to_value(status).unwrap(), name);
            let back: ConnectionStatus = serde_json::from_value(name.into()).unwrap();
            assert_eq!(back, status);
        }
    }

    #[test]
    fn an_unknown_name_does_not_parse() {
        assert!(serde_json::from_value::<ConnectionStatus>("open".into()).is_err());
    }
}
