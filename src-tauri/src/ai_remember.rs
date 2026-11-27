//! "Don't ask again" on an approval card (T139, DESIGN.md 3.2, 4.8.3, AC-167).
//!
//! The rule is made from the command the person approved, never from model text,
//! and only for R0, R1 and U: a card of R2 has no such choice (RL-02). The audit
//! event `rule.changed` is written before the rule exists, and a rule whose
//! event cannot be written is not made (RL-10). The command that was approved
//! runs either way.

use serde_json::Value;
use serux_console::{ActionEvent, ActionLog};
use serux_policy::{remember_pattern, LINUX_SHELL};
use serux_store::rules::{rule_changed_payload, RuleOp, StoredRule, RULE_ID_MAX};
use serux_types::event::{Actor, EventType};
use serux_types::permission::{RuleDecision, RuleLayer};

use crate::ai_approve::Remember;

#[cfg(test)]
#[path = "ai_remember_tests.rs"]
mod tests;

/// The rule and the layer it belongs to, or `None` when no rule may be made.
pub fn make_rule(scope: Remember, command: &str) -> Option<(StoredRule, RuleLayer)> {
    let pattern = remember_pattern(command)?;
    let layer = match scope {
        Remember::Session => RuleLayer::Session,
        Remember::Device => RuleLayer::Device,
    };
    let slug: String = pattern
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let prefix = match layer {
        RuleLayer::Session => "session-allow-",
        _ => "device-allow-",
    };
    let mut id = format!("{prefix}{slug}");
    id.truncate(RULE_ID_MAX);
    let rule = StoredRule {
        id,
        decision: RuleDecision::Allow,
        console: Some(LINUX_SHELL.to_owned()),
        pattern,
        note: Some("from an approval card".to_owned()),
    };
    Some((rule, layer))
}

/// Why a rule was not made.
#[derive(Debug, PartialEq, Eq)]
pub enum NotMade {
    /// No rule may be made from this command.
    NoPattern,
    /// The audit event could not be written, so nothing was changed.
    AuditFailed,
    /// The place that keeps the rule refused it.
    Refused,
}

/// Write `rule.changed`, then hand the rule to `keep`.
pub fn remember(
    scope: Remember,
    command: &str,
    log: &dyn ActionLog,
    action_id: &str,
    connection: &str,
    keep: impl FnOnce(StoredRule, RuleLayer) -> Result<(), ()>,
) -> Result<(), NotMade> {
    let (rule, layer) = make_rule(scope, command).ok_or(NotMade::NoPattern)?;
    let payload: Value = rule_changed_payload(RuleOp::Add, layer, &rule);
    log.append(ActionEvent {
        action_id: action_id.to_owned(),
        connection: connection.to_owned(),
        event_type: EventType::RuleChanged,
        actor: Actor::User,
        payload,
    })
    .map_err(|_| NotMade::AuditFailed)?;
    keep(rule, layer).map_err(|()| NotMade::Refused)
}
