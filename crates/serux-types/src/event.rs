//! Audit event types (DESIGN.md 4.13, ADR-0012).
//!
//! One event is one line of `events.jsonl`. Hash chaining and writing belong
//! to the store; this module only defines the shape.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::{ConnectionId, SessionId};

/// Who caused the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Actor {
    User,
    Ai,
    System,
}

/// The closed list of event types in DESIGN.md 4.13. A name that is not on the
/// list fails to parse, so a typo cannot reach the audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventType {
    #[serde(rename = "connection.state")]
    ConnectionState,
    #[serde(rename = "mode.changed")]
    ModeChanged,
    #[serde(rename = "rule.changed")]
    RuleChanged,
    #[serde(rename = "skill.loaded")]
    SkillLoaded,
    #[serde(rename = "skill.step")]
    SkillStep,
    #[serde(rename = "skill_draft.generated")]
    SkillDraftGenerated,
    #[serde(rename = "skill.saved")]
    SkillSaved,
    #[serde(rename = "host.probed")]
    HostProbed,
    #[serde(rename = "action.proposed")]
    ActionProposed,
    #[serde(rename = "action.decided")]
    ActionDecided,
    #[serde(rename = "action.approved")]
    ActionApproved,
    #[serde(rename = "action.rejected")]
    ActionRejected,
    #[serde(rename = "action.started")]
    ActionStarted,
    #[serde(rename = "action.finished")]
    ActionFinished,
    #[serde(rename = "credential.filled")]
    CredentialFilled,
    #[serde(rename = "llm.request")]
    LlmRequest,
    #[serde(rename = "llm.error")]
    LlmError,
    #[serde(rename = "takeover")]
    Takeover,
    #[serde(rename = "stop")]
    Stop,
    #[serde(rename = "log.gap")]
    LogGap,
    #[serde(rename = "session.started")]
    SessionStarted,
    #[serde(rename = "session.ended")]
    SessionEnded,
    #[serde(rename = "network.rejected")]
    NetworkRejected,
    /// Not written any more (ADR-0048). Older logs hold it, so it still reads.
    #[serde(rename = "consent.cloud")]
    ConsentCloud,
    /// A redaction category switched on or off, or a custom word added or removed.
    #[serde(rename = "redaction.changed")]
    RedactionChanged,
    /// A conversation directory was created (DESIGN.md 4.9.13).
    #[serde(rename = "conversation.started")]
    ConversationStarted,
    /// A stored conversation was opened again (DESIGN.md 4.9.13).
    #[serde(rename = "conversation.resumed")]
    ConversationResumed,
    /// The person linked another tab's connection to a conversation with `@`
    /// (DESIGN.md 3.6, ADR-0069). Written before the link takes effect.
    #[serde(rename = "conversation.linked")]
    ConversationLinked,
    /// The person unlinked it again, or its tab closed.
    #[serde(rename = "conversation.unlinked")]
    ConversationUnlinked,
    /// The person agreed to, or refused, a search service (DESIGN.md 4.9.14).
    #[serde(rename = "web.consent")]
    WebConsent,
    /// A web search: what was sent (redacted) and how it ended.
    #[serde(rename = "web.search")]
    WebSearch,
    /// A page read: the address (redacted), the decision and how it ended.
    #[serde(rename = "web.fetch")]
    WebFetch,
    /// The person rolled the conversation back to a checkpoint (DESIGN.md
    /// 4.13.3, RL-25).
    #[serde(rename = "checkpoint.rollback")]
    CheckpointRollback,
    /// A file the person attached went out with a message for the first time in
    /// this conversation (DESIGN.md 4.17.5, ADR-0064). Never holds a path.
    #[serde(rename = "attachment.added")]
    AttachmentAdded,
    /// An image the person confirmed went out in a request to a model (DESIGN.md
    /// 4.17.5, ADR-0063 I5). Written before the request is built; never holds
    /// a path or pixels.
    #[serde(rename = "attachment.sent")]
    AttachmentSent,
    /// The person rated an answer, or took the rating back (DESIGN.md 4.13.4).
    /// Written before the `feedback` line; never holds the note or the tags.
    #[serde(rename = "feedback.set")]
    FeedbackSet,
    /// A question card of `ask_user` has its result: answered, skipped, stopped or
    /// superseded by a model switch (DESIGN.md 4.9.16). Written before the result
    /// goes back to the model; never holds the questions or the answers.
    #[serde(rename = "question.answered")]
    QuestionAnswered,
    /// The model updated its task list with `update_todos` (DESIGN.md 4.9.17 (e)).
    /// Written before the result goes back to the model; holds counts only, never
    /// the text of an item.
    #[serde(rename = "todo.updated")]
    TodoUpdated,
    /// A `/aside` question is about to go to the model (DESIGN.md 4.9.17 (f)).
    /// Written before the request leaves; holds the size of the question, never
    /// its text or the answer.
    #[serde(rename = "side_question.asked")]
    SideQuestionAsked,
    /// A `read_pdf` call is about to return text to the model (DESIGN.md 4.17.6,
    /// ADR-0070). Written before the result goes back; never holds a path or text.
    #[serde(rename = "pdf.read")]
    PdfRead,
    /// A personal Skill was saved from a draft (DESIGN.md 4.9.7, ADR-0074).
    /// Written before the file is written; never holds the text or a path.
    #[serde(rename = "skill.exported")]
    SkillExported,
}

/// One line of `events.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Increases by one per event within a session.
    pub seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub ts: OffsetDateTime,
    pub session_id: SessionId,
    #[serde(rename = "type")]
    pub event_type: EventType,
    pub actor: Actor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<ConnectionId>,
    /// Links `action.*` events that belong to one AI action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    /// Type-specific details. Never holds credentials (RL-03).
    pub payload: serde_json::Value,
    /// Lowercase hex SHA-256 of the previous line (ADR-0012).
    pub prev_hash: String,
}

/// The payload of a `connection.state` event (T33, F-DEV-03). A reason is the
/// short, user-facing cause, for example "the connection was closed". It is
/// never a credential, a key or a path (RL-03).
pub fn connection_state_payload(
    status: crate::status::ConnectionStatus,
    reason: Option<&str>,
) -> serde_json::Value {
    match reason {
        Some(why) => serde_json::json!({ "state": status.as_str(), "reason": why }),
        None => serde_json::json!({ "state": status.as_str() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ConnectionId, SessionId};
    use time::macros::datetime;

    #[test]
    fn a_state_payload_names_the_state_and_an_optional_reason() {
        use crate::status::ConnectionStatus;

        let plain = connection_state_payload(ConnectionStatus::Connected, None);
        let why = connection_state_payload(
            ConnectionStatus::Disconnected,
            Some("the connection was closed"),
        );

        assert_eq!(plain, serde_json::json!({"state": "connected"}));
        assert_eq!(why["state"], "disconnected");
        assert_eq!(why["reason"], "the connection was closed");
    }

    fn event() -> AuditEvent {
        AuditEvent {
            seq: 7,
            ts: datetime!(2026-11-17 13:04:05.5 UTC),
            session_id: SessionId::new("a1b2c3").unwrap(),
            event_type: EventType::ConnectionState,
            actor: Actor::System,
            connection_id: Some("com:thor-a".parse::<ConnectionId>().unwrap()),
            action_id: None,
            payload: serde_json::json!({"state": "open"}),
            prev_hash: "ab".repeat(32),
        }
    }

    #[test]
    fn serializes_type_and_actor_as_documented_strings() {
        let json = serde_json::to_value(event()).unwrap();

        assert_eq!(json["type"], "connection.state");
        assert_eq!(json["actor"], "system");
        assert_eq!(json["connection_id"], "com:thor-a");
        assert_eq!(json["seq"], 7);
        assert_eq!(json["session_id"], "a1b2c3");
    }

    #[test]
    fn a_feedback_event_is_written_as_feedback_set() {
        let mut e = event();
        e.event_type = EventType::FeedbackSet;

        let json = serde_json::to_value(&e).unwrap();

        assert_eq!(json["type"], "feedback.set");
        let back: AuditEvent = serde_json::from_value(json).unwrap();
        assert_eq!(back.event_type, EventType::FeedbackSet);
    }

    #[test]
    fn absent_optional_fields_are_left_out() {
        let mut e = event();
        e.connection_id = None;
        let json = serde_json::to_value(&e).unwrap();

        assert!(json.get("connection_id").is_none());
        assert!(json.get("action_id").is_none());
    }

    #[test]
    fn round_trips_and_stays_on_one_line() {
        let mut e = event();
        e.action_id = Some("act-1".into());
        let line = serde_json::to_string(&e).unwrap();

        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<AuditEvent>(&line).unwrap(), e);
    }

    #[test]
    fn every_documented_event_type_has_a_stable_name() {
        let names = [
            "connection.state",
            "mode.changed",
            "rule.changed",
            "skill.loaded",
            "skill.step",
            "skill_draft.generated",
            "skill.saved",
            "host.probed",
            "action.proposed",
            "action.decided",
            "action.approved",
            "action.rejected",
            "action.started",
            "action.finished",
            "credential.filled",
            "llm.request",
            "llm.error",
            "takeover",
            "stop",
            "log.gap",
            "session.started",
            "session.ended",
            "network.rejected",
            "consent.cloud",
            "redaction.changed",
            "conversation.started",
            "conversation.resumed",
            "web.consent",
            "web.search",
            "web.fetch",
            "attachment.added",
            "attachment.sent",
            "checkpoint.rollback",
            "feedback.set",
            "question.answered",
            "todo.updated",
            "side_question.asked",
            "pdf.read",
            "skill.exported",
        ];
        for name in names {
            let t: EventType = serde_json::from_str(&format!("\"{name}\"")).unwrap();

            assert_eq!(serde_json::to_string(&t).unwrap(), format!("\"{name}\""));
        }
        assert!(serde_json::from_str::<EventType>("\"made.up\"").is_err());
    }

    #[test]
    fn rejects_an_unknown_actor_and_a_bad_session_id() {
        let good = serde_json::to_string(&event()).unwrap();

        assert!(serde_json::from_str::<AuditEvent>(&good.replace("system", "robot")).is_err());
        assert!(serde_json::from_str::<AuditEvent>(&good.replace("a1b2c3", "BAD ID")).is_err());
    }
}
