//! The single execution entry (DESIGN.md 4.8.5, 4.13, RL-01, RL-10, AC-162).
//!
//! `execute` takes an `Approved<AiAction>` and nothing else can be sent for the AI.
//! It writes `action.approved` and `action.started` first and only then gives the
//! bytes to the link: if either record cannot be written, nothing is sent.

use serde_json::{json, Value};
use serux_policy::{AiAction, Approved, Approver};
use serux_transport::{ByteLink, LinkError};
use serux_types::event::{Actor, EventType};
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;

/// One audit event of an action. The caller maps it to the session's log.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionEvent {
    pub action_id: String,
    pub connection: String,
    pub event_type: EventType,
    pub actor: Actor,
    /// Redacted text only; never a credential or its length (RL-03).
    pub payload: Value,
}

/// The audit log could not take the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditFailure;

/// Where the events of an action go. `append` returns only after the record is
/// stored, because the bytes are sent after it (RL-10).
pub trait ActionLog: Sync {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure>;
}

/// How the bytes reach the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Exec,
    Terminal,
    Serial,
}

/// What goes on the wire for an approved action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendPlan {
    pub channel: Channel,
    /// The exact bytes for the link, sentinel wrapping included.
    pub wire: Vec<u8>,
    /// The same bytes as text, already redacted by the caller; this is what the
    /// audit keeps. Credential bytes are never part of it (RL-03).
    pub sent_text: String,
    /// Who holds the write lease: `ai` or `human`.
    pub write_owner: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecError {
    /// An audit record could not be written, so nothing was sent.
    Audit,
    /// The records are written but the link refused the bytes.
    Link(LinkError),
    /// The command is not text, so it cannot be an exec command. Nothing was recorded.
    NotText,
    /// The sudo nonce is empty, too long, or holds more than letters and digits.
    /// Nothing was recorded.
    BadNonce,
}

/// The result of an action, as `action.finished` records it (DESIGN.md 4.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finish {
    pub status: ActionStatus,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub output_bytes: u64,
    pub truncated_bytes: u64,
    pub async_kernel_lines: u32,
    pub reason: Option<String>,
}

/// An action whose bytes have been handed to the link. The only way to write its
/// `action.finished`.
#[derive(Debug)]
pub struct Started {
    action_id: String,
    connection: String,
}

impl Started {
    pub fn action_id(&self) -> &str {
        &self.action_id
    }

    pub fn finish(self, log: &dyn ActionLog, finish: Finish) -> Result<(), AuditFailure> {
        log.append(ActionEvent {
            action_id: self.action_id,
            connection: self.connection,
            event_type: EventType::ActionFinished,
            actor: Actor::System,
            payload: json!({
                "status": finish.status.as_str(),
                "exit_code": finish.exit_code,
                "duration_ms": finish.duration_ms,
                "output_bytes": finish.output_bytes,
                "truncated_bytes": finish.truncated_bytes,
                "async_kernel_lines": finish.async_kernel_lines,
                "reason": finish.reason,
            }),
        })
    }
}

/// Records `action.approved` and `action.started`, then sends `plan.wire`.
///
/// On `ExecError::Audit` the link has received zero bytes. On `ExecError::Link`
/// both records exist, so the caller closes the action with `action.finished`.
pub fn execute(
    approved: Approved<AiAction>,
    plan: SendPlan,
    link: &dyn ByteLink,
    log: &dyn ActionLog,
) -> Result<Started, ExecError> {
    let started = authorize(approved, &plan, None, log)?;
    link.write(WriteBytes::Plain(plan.wire))
        .map_err(ExecError::Link)?;
    Ok(started)
}

/// Writes `action.approved` and `action.started`. Not public: the code that sends
/// bytes calls it first, so no path sends without the records (RL-10).
/// `rewritten_from` is the command as the model wrote it, when what is sent is a
/// rewrite of it (sudo); the audit then holds both.
pub(crate) fn authorize(
    approved: Approved<AiAction>,
    plan: &SendPlan,
    rewritten_from: Option<&str>,
    log: &dyn ActionLog,
) -> Result<Started, ExecError> {
    let approved_event = approved_event(&approved);
    let action = approved.into_action();
    let started = Started {
        action_id: action.id.clone(),
        connection: action.connection.clone(),
    };
    log.append(approved_event).map_err(|_| ExecError::Audit)?;
    log.append(started_event(&started, plan, rewritten_from))
        .map_err(|_| ExecError::Audit)?;
    Ok(started)
}

fn approved_event(approved: &Approved<AiAction>) -> ActionEvent {
    let action = approved.action();
    let by_person = approved.approver() == Approver::Person;
    let by = match approved.approver() {
        Approver::Person => "user",
        Approver::Policy => "policy",
        Approver::ModeSwitch => "mode_switch",
    };
    let mut payload = json!({
        "by": by,
        "edited": approved.was_edited(),
        "final_risk": approved.risk().label(),
        // A person must tick the box for R2; nothing else has one.
        "confirmed_ack": by_person && approved.risk() == serux_types::risk::Risk::R2,
    });
    if approved.was_edited() {
        payload["final_command"] = json!(action.command);
    }
    // The person clicked a command the model suggested (ADR-0042).
    if approved.source() == serux_policy::Source::UserClickedSuggestion {
        payload["suggested_by"] = json!("ai");
    }
    ActionEvent {
        action_id: action.id.clone(),
        connection: action.connection.clone(),
        event_type: EventType::ActionApproved,
        // A release by a mode switch is the person's own act: they switched.
        actor: if by_person || approved.approver() == Approver::ModeSwitch {
            Actor::User
        } else {
            Actor::System
        },
        payload,
    }
}

fn started_event(started: &Started, plan: &SendPlan, rewritten_from: Option<&str>) -> ActionEvent {
    let mut payload = json!({
        "sent": plan.sent_text,
        "sent_len": plan.wire.len(),
        "write_owner": plan.write_owner,
    });
    if let Some(original) = rewritten_from {
        payload["rewritten_from"] = json!(original);
    }
    ActionEvent {
        action_id: started.action_id.clone(),
        connection: started.connection.clone(),
        event_type: EventType::ActionStarted,
        actor: Actor::System,
        payload,
    }
}
