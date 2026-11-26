//! Permission modes and rule decisions (DESIGN.md 4.8.1, 4.8.3). Shared so the
//! store can read and write them; only `serux-policy` acts on them.

use serde::{Deserialize, Serialize};

/// How much an AI action may do without asking (DESIGN.md 4.8.1). There is no mode
/// that skips confirmation of R2 (RL-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Every AI action that sends bytes is refused. The person can run a suggestion by clicking it.
    Observe,
    /// R0 runs alone; R1 and U ask; R2 asks alone; R3 is refused.
    Ask,
    /// R0 and R1 run alone. Lasts for one session and goes back to `Ask` on reconnect.
    Auto,
}

impl Mode {
    /// A mode a device may keep as its default. `Auto` is never a default (DESIGN.md 4.8.1).
    pub fn can_be_default(self) -> bool {
        !matches!(self, Self::Auto)
    }
}

/// What a rule says about the commands it matches (DESIGN.md 4.8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleDecision {
    Allow,
    Ask,
    Deny,
}

/// Where a rule comes from (DESIGN.md 4.8.3). The organization layer is kept so
/// the order is already there; v0.3 reads no organization file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleLayer {
    Builtin,
    Org,
    User,
    Device,
    Session,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_decisions_are_written_in_lower_case() {
        assert_eq!(
            serde_json::to_string(&Mode::Observe).unwrap_or_default(),
            "\"observe\""
        );
        assert_eq!(
            serde_json::to_string(&RuleDecision::Deny).unwrap_or_default(),
            "\"deny\""
        );
        assert_eq!(
            serde_json::to_string(&RuleLayer::Session).unwrap_or_default(),
            "\"session\""
        );
        assert!(serde_json::from_str::<Mode>("\"yolo\"").is_err());
    }

    #[test]
    fn auto_cannot_be_a_device_default() {
        assert!(Mode::Observe.can_be_default());
        assert!(Mode::Ask.can_be_default());
        assert!(!Mode::Auto.can_be_default());
    }
}
