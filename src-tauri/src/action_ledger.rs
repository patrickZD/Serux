//! The actions of the running turn, seen from the audit events they write (T142,
//! DESIGN.md 4.7.5, 4.13.3, AC-169).
//!
//! The ledger does not decide anything. It watches the `action.*` events as they
//! go to the audit log, so what Stop reports (what ran, what did not, what is
//! unknown) is what the audit says and not a second opinion. Stop closes the
//! actions that never ended: a stop kills the turn task, so a dropped executor
//! writes no `action.finished` of its own. What an executor still writes for an
//! action Stop has closed is dropped, so an action ends once. It also keeps
//! which conversation proposed each action, so `read_action_output` reads only
//! a conversation's own (ADR-0062 B17).

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use serux_console::ActionEvent;
use serux_types::event::EventType;

#[cfg(test)]
#[path = "action_ledger_tests.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    /// Proposed; no byte has gone out.
    Proposed,
    /// `action.started`: bytes went out, no end signal yet.
    Started,
    /// `action.finished` with this status.
    Ended(String),
    /// Refused by the policy or by the person.
    Rejected,
    /// Closed by Stop; the status is what Stop wrote.
    Closed(&'static str),
}

#[derive(Debug, Clone)]
struct Entry {
    action_id: String,
    device: String,
    connection: String,
    command: String,
    /// The conversation that proposed it; `None` for events without an id.
    conversation: Option<String>,
    stage: Stage,
}

/// What the audit sink should do with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    Keep,
    /// Stop already ended this action; a second end would contradict it.
    Skip,
}

/// An action Stop ended, and the event to write for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub action_id: String,
    pub device: String,
    pub connection: String,
    /// `cancelled` (nothing was sent) or `unknown` (something was).
    pub status: &'static str,
}

/// One line of the list in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// `executed`, `not_executed` or `unknown`.
    pub group: &'static str,
    pub command: String,
}

/// What Stop found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StopReport {
    pub executed: Vec<String>,
    pub cancelled: Vec<String>,
    pub unknown: Vec<String>,
    pub closed: Vec<Closed>,
    /// Connections that had an action running: where an interrupt would go.
    pub running_connections: Vec<String>,
    pub list: Vec<ListItem>,
    /// The same ids with their device, so each device's log gets only its own.
    pub rows: Vec<Row>,
}

/// An action id that counts in the `stop` event of its device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub device: String,
    pub action_id: String,
    /// `executed`, `cancelled` or `unknown`.
    pub kind: &'static str,
}

#[derive(Default)]
pub struct ActionLedger {
    entries: Mutex<Vec<Entry>>,
    /// Action id to the conversation that proposed it, kept until the session
    /// of its device ends: `begin_turn` starts a new list, it does not make an
    /// earlier action anyone else's (ADR-0062 B17). Actions without a
    /// conversation id are not in it. A leaf lock: never held while `entries`
    /// is taken.
    owners: Mutex<HashMap<String, Owner>>,
}

/// Who proposed an action, and on which device's session.
struct Owner {
    conversation: String,
    device: String,
}

fn text(payload: &Value, key: &str) -> String {
    payload
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The `conversation_id` payload key; absent means the unnamed conversation.
fn conversation_of(payload: &Value) -> Option<String> {
    payload
        .get("conversation_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl ActionLedger {
    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the conversation `conv` proposed the action `action_id`, in
    /// this or an earlier turn. An unknown id is no one's.
    pub fn proposed_by(&self, action_id: &str, conv: &str) -> bool {
        let owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        owners
            .get(action_id)
            .is_some_and(|o| o.conversation == conv)
    }

    /// The first proposal of an id names its owner; a later event that names
    /// another conversation does not change it.
    fn note_owner(&self, device: &str, action_id: &str, payload: &Value) {
        let Some(conversation) = conversation_of(payload) else {
            return;
        };
        let mut owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        owners.entry(action_id.to_owned()).or_insert(Owner {
            conversation,
            device: device.to_owned(),
        });
    }

    /// The session of `device` ended: who proposed its actions is forgotten,
    /// so the map does not grow for the life of the app. A closed session's
    /// output cannot be read back anyway.
    pub fn session_ended(&self, device: &str) {
        let mut owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        owners.retain(|_, o| o.device != device);
    }

    /// A new turn of one conversation: its list is about this turn's actions.
    /// Other conversations' actions stay.
    pub fn begin_turn(&self, conv: Option<&str>) {
        self.lock().retain(|e| e.conversation.as_deref() != conv);
    }

    /// Note an event on its way to the audit log.
    pub fn observe(&self, device: &str, event: &ActionEvent) -> Observed {
        self.note(
            device,
            event.event_type,
            &event.action_id,
            &event.connection,
            &event.payload,
        )
    }

    /// As `observe`, for the entry the audit sink is handed: `action_id` and
    /// `connection` are in its payload (see `ActionAudit`). An entry without an
    /// `action_id` is not an action event and passes.
    pub fn observe_entry(&self, device: &str, event_type: EventType, payload: &Value) -> Observed {
        let action_id = text(payload, "action_id");
        if action_id.is_empty() {
            return Observed::Keep;
        }
        self.note(
            device,
            event_type,
            &action_id,
            &text(payload, "connection"),
            payload,
        )
    }

    fn note(
        &self,
        device: &str,
        event_type: EventType,
        action_id: &str,
        connection: &str,
        payload: &Value,
    ) -> Observed {
        if event_type == EventType::ActionProposed {
            self.note_owner(device, action_id, payload);
        }
        let mut entries = self.lock();
        if event_type == EventType::ActionProposed {
            entries.push(Entry {
                action_id: action_id.to_owned(),
                device: device.to_owned(),
                connection: connection.to_owned(),
                command: text(payload, "command"),
                conversation: conversation_of(payload),
                stage: Stage::Proposed,
            });
            return Observed::Keep;
        }
        let Some(entry) = entries.iter_mut().find(|e| e.action_id == action_id) else {
            return Observed::Keep;
        };
        match event_type {
            EventType::ActionStarted => entry.stage = Stage::Started,
            EventType::ActionRejected => entry.stage = Stage::Rejected,
            EventType::ActionFinished => {
                if matches!(entry.stage, Stage::Closed(_)) {
                    return Observed::Skip;
                }
                entry.stage = Stage::Ended(text(payload, "status"));
            }
            _ => {}
        }
        Observed::Keep
    }

    /// Close every action of one conversation that has not ended and say what
    /// its turn did. Other conversations' actions are not touched.
    pub fn stop(&self, conv: Option<&str>) -> StopReport {
        self.stop_where(conv, None)
    }

    /// As `stop`, for the actions on one connection only: a tab linked with `@`
    /// closed while another conversation still ran something on it (ADR-0069).
    pub fn stop_connection(&self, conv: Option<&str>, connection: &str) -> StopReport {
        self.stop_where(conv, Some(connection))
    }

    fn stop_where(&self, conv: Option<&str>, connection: Option<&str>) -> StopReport {
        let mut entries = self.lock();
        let mut report = StopReport::default();
        for e in entries.iter_mut().filter(|e| {
            e.conversation.as_deref() == conv && connection.is_none_or(|c| e.connection == c)
        }) {
            match e.stage {
                Stage::Proposed => close(e, "cancelled", &mut report),
                Stage::Started => {
                    report.running_connections.push(e.connection.clone());
                    close(e, "unknown", &mut report);
                }
                _ => {}
            }
            report_group(e, &mut report);
        }
        report.running_connections.sort();
        report.running_connections.dedup();
        report
    }
}

fn close(e: &mut Entry, status: &'static str, report: &mut StopReport) {
    e.stage = Stage::Closed(status);
    report.closed.push(Closed {
        action_id: e.action_id.clone(),
        device: e.device.clone(),
        connection: e.connection.clone(),
        status,
    });
}

/// Where an action goes in the list: it ran, it did not run, or nobody knows.
fn report_group(e: &Entry, report: &mut StopReport) {
    let (group, ids): (&'static str, Option<&mut Vec<String>>) = match &e.stage {
        Stage::Ended(s)
            if matches!(
                s.as_str(),
                "succeeded" | "failed" | "completed" | "timed_out"
            ) =>
        {
            ("executed", Some(&mut report.executed))
        }
        Stage::Ended(s) if s == "cancelled" => ("not_executed", None),
        Stage::Ended(_) | Stage::Closed("unknown") => ("unknown", Some(&mut report.unknown)),
        Stage::Closed(_) => ("not_executed", Some(&mut report.cancelled)),
        Stage::Rejected | Stage::Proposed | Stage::Started => ("not_executed", None),
    };
    if let Some(ids) = ids {
        ids.push(e.action_id.clone());
        report.rows.push(Row {
            device: e.device.clone(),
            action_id: e.action_id.clone(),
            kind: match group {
                "executed" => "executed",
                "unknown" => "unknown",
                _ => "cancelled",
            },
        });
    }
    report.list.push(ListItem {
        group,
        command: e.command.clone(),
    });
}

impl crate::ai_exec_report::ActionLookup for ActionLedger {
    fn conversation_of(&self, action_id: &str) -> Option<String> {
        let owners = self.owners.lock().unwrap_or_else(PoisonError::into_inner);
        owners.get(action_id).map(|o| o.conversation.clone())
    }
}
