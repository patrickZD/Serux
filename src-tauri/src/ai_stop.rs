//! What Stop writes to the audit log (T142, DESIGN.md 4.7.5, 4.13.3, AC-169).
//!
//! A stop kills the turn task, so the executors it dropped write nothing. This
//! writes the end of each action the ledger had to close, and one `stop` event
//! per device with the three lists. The writer is given in, so the lists are
//! tested without a session on disk.

use serde_json::json;
use serux_types::event::{Actor, EventType};
use time::OffsetDateTime;

use crate::action_ledger::StopReport;
use crate::audit_queue::AuditEntry;

#[cfg(test)]
#[path = "ai_stop_tests.rs"]
mod tests;

/// Write the ends of the closed actions, then the `stop` event of each device
/// that had actions this turn. A write that fails is not retried: Stop never
/// waits on the log (RL-05).
pub fn finish(
    report: &StopReport,
    interrupt: bool,
    conv: Option<&str>,
    write: &dyn Fn(&str, AuditEntry),
) {
    let now = OffsetDateTime::now_utc();
    // The key is omitted for the unnamed conversation, so old readers see no change.
    let tag = |mut payload: serde_json::Value| {
        if let (Some(id), Some(map)) = (conv, payload.as_object_mut()) {
            map.insert("conversation_id".to_owned(), json!(id));
        }
        payload
    };
    for c in &report.closed {
        write(
            &c.device,
            AuditEntry {
                ts: now,
                event_type: EventType::ActionFinished,
                actor: Actor::System,
                payload: tag(json!({
                    "action_id": c.action_id,
                    "connection": c.connection,
                    "status": c.status,
                    "exit_code": null,
                    "reason": "stopped",
                })),
            },
        );
    }
    let mut devices: Vec<&str> = report.rows.iter().map(|r| r.device.as_str()).collect();
    devices.sort_unstable();
    devices.dedup();
    for device in devices {
        let ids = |kind: &str| -> Vec<&str> {
            report
                .rows
                .iter()
                .filter(|r| r.device == device && r.kind == kind)
                .map(|r| r.action_id.as_str())
                .collect()
        };
        write(
            device,
            AuditEntry {
                ts: now,
                event_type: EventType::Stop,
                actor: Actor::User,
                payload: tag(json!({
                    "interrupt": interrupt,
                    "cancelled": ids("cancelled"),
                    "executed": ids("executed"),
                    "unknown": ids("unknown"),
                })),
            },
        );
    }
}
