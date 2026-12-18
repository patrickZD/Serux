//! `events.jsonl` of a conversation directory (DESIGN.md 4.9.13, AC-99).
//!
//! The same hash-chained event format as a session's log (ADR-0012). The
//! `session_id` key holds the conversation id, so the chain check and the
//! export tools need no second shape. Every append is fsynced before it
//! returns: the callers acknowledge a settings change or send a request only
//! after this succeeds (RL-10).

use std::fs::{File, OpenOptions};
use std::path::Path;

use serux_types::event::{AuditEvent, EventType};
use serux_types::ids::SessionId;

use crate::conversation::is_valid_id;
use crate::events::{EventDraft, EventWriter};
use crate::StoreError;

/// File name inside the conversation directory.
pub const EVENTS_FILE: &str = "events.jsonl";

/// The event types a conversation log may hold (DESIGN.md 4.9.13). Device
/// events (`action.*`, `host.probed`, ...) belong to the device's session.
pub fn is_conversation_event(t: EventType) -> bool {
    matches!(
        t,
        EventType::ConversationStarted
            | EventType::ConversationResumed
            | EventType::ConversationLinked
            | EventType::ConversationUnlinked
            | EventType::LlmRequest
            | EventType::LlmError
            // History only (ADR-0048): older logs hold it, nothing writes it now.
            | EventType::ConsentCloud
            | EventType::RedactionChanged
            // Web tools (ADR-0044): they work with no device, so their events
            // belong to the conversation.
            | EventType::WebConsent
            | EventType::WebSearch
            | EventType::WebFetch
            // Rollback is a change of the conversation, whatever devices it touched.
            | EventType::CheckpointRollback
            // The files a message carries are the conversation's, with or without a device.
            | EventType::AttachmentAdded
            | EventType::AttachmentSent
            // A rating belongs to the conversation it is written in (DESIGN.md 4.13.4).
            | EventType::FeedbackSet
            // A Skill file loaded for the model, by `load_skill` or `/<name>`: it belongs
            // to the conversation, with or without a device (DESIGN.md 4.13.4).
            | EventType::SkillLoaded
            // A question card belongs to the conversation that asked it (DESIGN.md 4.9.16).
            | EventType::QuestionAnswered
            // The task list is the conversation's, with or without a device (DESIGN.md 4.9.17 (e)).
            | EventType::TodoUpdated
            | EventType::SideQuestionAsked
            // A PDF read belongs to the conversation that requested it (DESIGN.md 4.17.6).
            | EventType::PdfRead
            // Skill draft, save and export belong to the conversation they came from
            // (DESIGN.md 4.9.7, ADR-0074).
            | EventType::SkillDraftGenerated
            | EventType::SkillSaved
            | EventType::SkillExported
    )
}

/// The search services this conversation's own log says were agreed to
/// (`web.consent` with `result = granted`), in the order they were granted. A
/// conversation with no device keeps its consent here (DESIGN.md 4.9.14). A log
/// that is missing or cannot be read grants nothing, so the person is asked
/// again rather than a service being used unasked.
pub fn granted_providers(dir: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(dir.join(EVENTS_FILE)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let payload = &value["payload"];
        if value["type"] == "web.consent" && payload["result"] == "granted" {
            if let Some(provider) = payload["provider"].as_str() {
                if !out.iter().any(|p| p == provider) {
                    out.push(provider.to_owned());
                }
            }
        }
    }
    out
}

pub struct ConversationEvents {
    writer: EventWriter<File>,
    sync: File,
}

impl ConversationEvents {
    /// Open `<dir>/events.jsonl`, creating it. An existing log is verified and
    /// the chain continues; a broken chain is refused and left as found.
    pub fn open(dir: &Path, id: &str) -> Result<Self, StoreError> {
        if !is_valid_id(id) {
            return Err(StoreError::InvalidInput("conversation id".to_owned()));
        }
        let session = SessionId::new(id).map_err(|e| StoreError::InvalidInput(e.to_string()))?;
        let path = dir.join(EVENTS_FILE);
        let writer = EventWriter::open(&path, session)?;
        // A second handle only to fsync: `EventWriter` owns the first.
        let sync = OpenOptions::new().append(true).open(&path)?;
        Ok(Self { writer, sync })
    }

    /// Append one event and fsync. An event type that does not belong in a
    /// conversation log is refused, so a device event cannot land here.
    pub fn append(&mut self, draft: EventDraft) -> Result<AuditEvent, StoreError> {
        if !is_conversation_event(draft.event_type) {
            return Err(StoreError::InvalidInput("event type".to_owned()));
        }
        let event = self.writer.append(draft)?;
        self.sync.sync_all()?;
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation;
    use crate::hash_chain::verify;
    use crate::testutil::TempDir;
    use serux_types::event::Actor;
    use time::macros::datetime;

    fn draft(t: EventType, payload: serde_json::Value) -> EventDraft {
        EventDraft {
            ts: datetime!(2026-11-22 10:00:00 UTC),
            event_type: t,
            actor: Actor::System,
            connection_id: None,
            action_id: None,
            payload,
        }
    }

    fn fresh(home: &TempDir) -> (conversation::ConversationDir, ConversationEvents) {
        let dir = conversation::create(home.path(), datetime!(2026-11-22 10:00:00 UTC)).unwrap();
        let events = ConversationEvents::open(&dir.path, &dir.id).unwrap();
        (dir, events)
    }

    fn text(dir: &conversation::ConversationDir) -> String {
        std::fs::read_to_string(dir.path.join(EVENTS_FILE)).unwrap()
    }

    #[test]
    fn all_six_event_types_chain_and_carry_the_conversation_id() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        for t in [
            EventType::ConversationStarted,
            EventType::ConversationResumed,
            EventType::LlmRequest,
            EventType::LlmError,
            EventType::ConsentCloud,
            EventType::RedactionChanged,
        ] {
            w.append(draft(t, serde_json::json!({}))).unwrap();
        }
        let log = text(&dir);

        assert_eq!(log.lines().count(), 6);
        assert_eq!(verify(&log), Ok(()));
        let first: serde_json::Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
        assert_eq!(first["session_id"], dir.id.as_str());
        assert_eq!(first["type"], "conversation.started");
        assert!(first.get("connection_id").is_none());
    }

    #[test]
    fn reopening_continues_the_chain() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(EventType::ConversationStarted, serde_json::json!({})))
            .unwrap();
        drop(w);

        let mut again = ConversationEvents::open(&dir.path, &dir.id).unwrap();
        let e = again
            .append(draft(EventType::LlmRequest, serde_json::json!({})))
            .unwrap();

        assert_eq!(e.seq, 1);
        assert_eq!(verify(&text(&dir)), Ok(()));
    }

    #[test]
    fn a_device_event_is_refused_and_nothing_is_written() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);

        let refused = w.append(draft(EventType::HostProbed, serde_json::json!({})));

        assert!(matches!(refused, Err(StoreError::InvalidInput(_))));
        assert_eq!(text(&dir), "");
    }

    #[test]
    fn a_bad_id_or_a_missing_folder_is_refused() {
        let home = TempDir::new();
        let (dir, _w) = fresh(&home);

        assert!(matches!(
            ConversationEvents::open(&dir.path, "../x"),
            Err(StoreError::InvalidInput(_))
        ));
        assert!(matches!(
            ConversationEvents::open(&dir.path.join("gone"), &dir.id),
            Err(StoreError::Io(_))
        ));
    }

    #[test]
    fn a_log_of_another_conversation_is_refused_and_left_alone() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(EventType::ConversationStarted, serde_json::json!({})))
            .unwrap();
        drop(w);
        let before = text(&dir);

        let other = "20200101-000000-abcd";

        assert!(matches!(
            ConversationEvents::open(&dir.path, other),
            Err(StoreError::BrokenChain { .. })
        ));
        assert_eq!(text(&dir), before);
    }

    #[test]
    fn a_tampered_line_breaks_the_chain_on_reopen() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        for _ in 0..2 {
            w.append(draft(EventType::LlmRequest, serde_json::json!({"turn": 1})))
                .unwrap();
        }
        drop(w);
        let path = dir.path.join(EVENTS_FILE);
        let edited = text(&dir).replacen("\"turn\":1", "\"turn\":9", 1);
        std::fs::write(&path, edited).unwrap();

        assert!(matches!(
            ConversationEvents::open(&dir.path, &dir.id),
            Err(StoreError::BrokenChain { .. })
        ));
    }

    #[test]
    fn web_events_chain_in_a_conversation_log() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        for t in [
            EventType::WebConsent,
            EventType::WebSearch,
            EventType::WebFetch,
        ] {
            w.append(draft(t, serde_json::json!({"provider": "brave"})))
                .unwrap();
        }
        let log = text(&dir);

        assert_eq!(log.lines().count(), 3);
        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"web.consent\""));
        assert!(log.contains("\"type\":\"web.search\""));
        assert!(log.contains("\"type\":\"web.fetch\""));
    }

    #[test]
    fn an_attachment_event_belongs_to_the_conversation_and_chains() {
        assert!(is_conversation_event(EventType::AttachmentAdded));
        assert!(is_conversation_event(EventType::AttachmentSent));
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::AttachmentAdded,
            serde_json::json!({"attachment_id": "tok", "name": "boot.log", "bytes": 10, "lines": 2}),
        ))
        .unwrap();
        w.append(draft(
            EventType::AttachmentSent,
            serde_json::json!({"attachment_id": "tok", "endpoint_id": "e", "model": "m"}),
        ))
        .unwrap();
        w.append(draft(EventType::LlmRequest, serde_json::json!({"turn": 1})))
            .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"attachment.added\""));
        assert!(log.contains("\"type\":\"attachment.sent\""));
        // A reader that opens the log again continues the chain past the new type.
        drop(w);
        assert!(ConversationEvents::open(&dir.path, &dir.id).is_ok());
    }

    #[test]
    fn a_log_without_the_attachment_type_still_opens_and_verifies() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(EventType::WebFetch, serde_json::json!({"n": 1})))
            .unwrap();
        drop(w);
        let log = text(&dir);

        assert!(!log.contains("attachment"));
        assert_eq!(verify(&log), Ok(()));
        assert!(ConversationEvents::open(&dir.path, &dir.id).is_ok());
    }

    #[test]
    fn a_feedback_event_chains_in_a_conversation_log() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::FeedbackSet,
            serde_json::json!({"conversation_id": dir.id, "answer_seq": 1, "state": "helpful"}),
        ))
        .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"feedback.set\""));
    }

    #[test]
    fn a_skill_loaded_event_chains_in_a_conversation_log() {
        assert!(is_conversation_event(EventType::SkillLoaded));
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::SkillLoaded,
            serde_json::json!({"name": "flash-check", "version": null, "source": "builtin",
                "file": "SKILL.md", "sha256": "00", "via": "ai", "conversation_id": dir.id}),
        ))
        .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"skill.loaded\""));
    }

    #[test]
    fn a_question_answered_event_chains_in_a_conversation_log() {
        assert!(is_conversation_event(EventType::QuestionAnswered));
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::QuestionAnswered,
            serde_json::json!({"conversation_id": dir.id, "question_count": 2,
                "state": "answered", "answered_count": 1}),
        ))
        .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"question.answered\""));
    }

    #[test]
    fn a_checkpoint_rollback_chains_in_a_conversation_log() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::CheckpointRollback,
            serde_json::json!({"checkpoint_id": "cp-000001"}),
        ))
        .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"checkpoint.rollback\""));
    }

    fn consent(provider: &str, result: &str) -> EventDraft {
        draft(
            EventType::WebConsent,
            serde_json::json!({"provider": provider, "scope": "conversation", "result": result}),
        )
    }

    #[test]
    fn the_services_a_conversation_was_granted_are_read_back_from_its_log() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(consent("brave", "granted")).unwrap();
        w.append(consent("lab", "denied")).unwrap();
        w.append(consent("ds", "granted")).unwrap();
        w.append(draft(
            EventType::WebSearch,
            serde_json::json!({"provider": "other", "result": "granted"}),
        ))
        .unwrap();
        drop(w);

        assert_eq!(granted_providers(&dir.path), ["brave", "ds"]);
    }

    #[test]
    fn a_missing_or_unreadable_log_grants_nothing() {
        let home = TempDir::new();
        let (dir, _w) = fresh(&home);
        assert!(granted_providers(&dir.path).is_empty());
        assert!(granted_providers(&dir.path.join("gone")).is_empty());
        std::fs::write(
            dir.path.join(EVENTS_FILE),
            "not json\n{\"type\":\"web.consent\"}\n",
        )
        .unwrap();
        assert!(granted_providers(&dir.path).is_empty());
    }

    // ADR-0048: `consent.cloud` is history. A log written before the first-send
    // confirmation was removed still verifies, reopens and takes new events.
    #[test]
    fn an_old_consent_cloud_event_stays_readable_and_the_chain_continues() {
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(EventType::ConversationStarted, serde_json::json!({})))
            .unwrap();
        w.append(draft(
            EventType::ConsentCloud,
            serde_json::json!({"endpoint_id": "cloud-a", "allowed": true}),
        ))
        .unwrap();
        drop(w);
        assert!(text(&dir).contains("\"consent.cloud\""));

        let mut again = ConversationEvents::open(&dir.path, &dir.id).unwrap();
        let e = again
            .append(draft(EventType::LlmRequest, serde_json::json!({})))
            .unwrap();

        assert_eq!(e.seq, 2);
        assert_eq!(verify(&text(&dir)), Ok(()));
    }

    #[test]
    fn skill_draft_save_and_export_events_chain_in_a_conversation_log() {
        assert!(is_conversation_event(EventType::SkillDraftGenerated));
        assert!(is_conversation_event(EventType::SkillSaved));
        assert!(is_conversation_event(EventType::SkillExported));
        let home = TempDir::new();
        let (dir, mut w) = fresh(&home);
        w.append(draft(
            EventType::SkillDraftGenerated,
            serde_json::json!({"conversation_id": dir.id, "source": "conversation",
                "name": "flash-check", "turns": 2}),
        ))
        .unwrap();
        w.append(draft(
            EventType::SkillSaved,
            serde_json::json!({"conversation_id": dir.id, "name": "flash-check",
                "version": null, "bytes": 120, "sha256": "00", "replaced": "none"}),
        ))
        .unwrap();
        w.append(draft(
            EventType::SkillExported,
            serde_json::json!({"conversation_id": dir.id, "name": "flash-check",
                "version": null, "target": "codex", "files": 1, "bytes": 120, "replaced": false}),
        ))
        .unwrap();
        let log = text(&dir);

        assert_eq!(verify(&log), Ok(()));
        assert!(log.contains("\"type\":\"skill_draft.generated\""));
        assert!(log.contains("\"type\":\"skill.saved\""));
        assert!(log.contains("\"type\":\"skill.exported\""));
    }
}
