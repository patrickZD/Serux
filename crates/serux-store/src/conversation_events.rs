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
            | EventType::LlmRequest
            | EventType::LlmError
            // History only (ADR-0048): older logs hold it, nothing writes it now.
            | EventType::ConsentCloud
            | EventType::RedactionChanged
    )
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
}
