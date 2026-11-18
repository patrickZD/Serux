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

#[cfg(test)]
mod tests {
    use super::*;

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
