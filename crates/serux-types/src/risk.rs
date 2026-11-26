//! The risk of an action (DESIGN.md 4.8.2). Shared so the agent, the audit and the
//! window can name it; only `serux-policy` decides it.

use serde::{Deserialize, Serialize};

/// How much harm an action can do, from least to most. The order is the one the
/// whole of a command line is judged by: the highest part wins (DESIGN.md 4.8.2).
///
/// `U` sits between R1 and R2: a command that cannot be classified asks the
/// person, but it never ranks above something known to be high risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Risk {
    /// Reads only: changes nothing that lasts, nor the running state.
    R0,
    /// A change to the running state that can be undone and does not touch boot or the link.
    R1,
    /// Not classified: an unknown program, text that was not understood.
    U,
    /// High risk: lasting changes, may cut the link or stop the board, may drive an actuator.
    R2,
    /// Forbidden: cannot be undone, or changes the device for good. Never sent by the AI.
    R3,
}

impl Risk {
    /// The name the audit and the window use.
    pub fn label(self) -> &'static str {
        match self {
            Self::R0 => "R0",
            Self::R1 => "R1",
            Self::U => "U",
            Self::R2 => "R2",
            Self::R3 => "R3",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_is_the_one_a_whole_command_is_judged_by() {
        assert!(Risk::R0 < Risk::R1);
        assert!(Risk::R1 < Risk::U);
        assert!(Risk::U < Risk::R2);
        assert!(Risk::R2 < Risk::R3);
        let all = [Risk::R3, Risk::R0, Risk::U, Risk::R2, Risk::R1];
        assert_eq!(all.iter().copied().max(), Some(Risk::R3));
    }

    #[test]
    fn it_is_written_as_its_name() {
        for risk in [Risk::R0, Risk::R1, Risk::U, Risk::R2, Risk::R3] {
            let json = serde_json::to_string(&risk).unwrap_or_default();
            assert_eq!(json, format!("\"{}\"", risk.label()));
        }
    }
}
