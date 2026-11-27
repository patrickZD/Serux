use serde_json::{json, Value};
use serux_store::chat::ChatTurn;
use serux_store::checkpoint::Reason;
use serux_store::conversation::{self, CHAT_FILE};
use serux_store::testutil::TempDir;
use serux_types::event::EventType;
use time::macros::datetime;
use time::OffsetDateTime;

use super::*;
use crate::audit_queue::NO_DEVICE;
use crate::chat_log::{ChatRecord, ChatSink};

const NOW: OffsetDateTime = datetime!(2026-11-27 10:00:00 UTC);

struct Rig {
    home: TempDir,
    files: ConversationFiles,
    id: String,
}

fn rig() -> Rig {
    let home = TempDir::new();
    let files = ConversationFiles::new(home.path().to_path_buf());
    let id = files.activate(&conversation::new_id(NOW), NOW).unwrap();
    Rig { home, files, id }
}

impl Rig {
    fn dir(&self) -> std::path::PathBuf {
        conversation::conversation_path(self.home.path(), &self.id).unwrap()
    }

    fn put(&self, turn: u64, record: &ChatRecord<'_>) {
        let t = ChatTurn {
            ts: NOW,
            turn,
            endpoint: "ep",
            model: "m",
        };
        self.files.put_chat(NO_DEVICE, &t, record, &[]).unwrap();
    }

    fn user(&self, turn: u64, text: &str) {
        let body =
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": text}]}]});
        self.put(
            turn,
            &ChatRecord::Out {
                prompt_version: "p1",
                body: &body,
            },
        );
    }

    fn answer(&self, turn: u64) {
        let body = json!([{"type": "text", "text": "ok"}]);
        self.put(
            turn,
            &ChatRecord::In {
                body: &body,
                usage: None,
            },
        );
    }

    fn tool_result(&self, turn: u64) {
        let body = json!({"messages": [{"role": "user", "content": [{"type": "tool_result", "content": "x"}]}]});
        self.put(
            turn,
            &ChatRecord::Out {
                prompt_version: "p1",
                body: &body,
            },
        );
        let tool = json!({"call_id": "c1", "content": "x", "is_error": false});
        self.put(turn, &ChatRecord::Tool { body: &tool });
    }

    fn decided(&self, verdict: &str, action: &str) {
        let payload = json!({"verdict": verdict, "action_id": action});
        self.files.before(EventType::ActionDecided, &payload);
    }

    fn events(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir().join("events.jsonl"))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }
}

#[test]
fn checkpoint_a_user_message_gets_one_before_its_line_and_tool_results_get_none() {
    let r = rig();

    r.user(1, "first");
    r.answer(1);
    r.tool_result(1);
    r.user(2, "second");

    let all = r.files.checkpoint_list(&r.id).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(
        (all[0].message_count, all[0].reason),
        (0, Reason::UserMessage)
    );
    assert_eq!((all[1].message_count, all[1].tool_call_count), (4, 1));
    assert_eq!(all[1].turn, 2);
}

#[test]
fn checkpoint_an_action_that_needs_approval_gets_one_and_an_allowed_one_does_not() {
    let r = rig();
    r.user(1, "go");
    r.answer(1);

    r.decided("allow", "a1");
    r.decided("ask", "a2");
    r.decided("ask_strong", "a3");
    r.decided("deny", "a4");

    let all = r.files.checkpoint_list(&r.id).unwrap();
    let pending: Vec<_> = all
        .iter()
        .filter(|c| c.reason == Reason::PendingAction)
        .collect();
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[0].message_count, 2);
}

#[test]
fn checkpoint_device_bytes_count_what_started_and_pending_ends_when_decided() {
    let r = rig();
    r.user(1, "go");
    r.decided("ask", "a1");
    r.files.after(
        EventType::ActionStarted,
        &json!({"action_id": "a1", "sent_len": 40}),
    );
    r.files.after(
        EventType::ActionStarted,
        &json!({"action_id": "a2", "sent_len": 2}),
    );
    r.decided("ask", "a3");
    r.files
        .after(EventType::ActionApproved, &json!({"action_id": "a1"}));
    r.user(2, "more");

    let all = r.files.checkpoint_list(&r.id).unwrap();
    assert_eq!(all.last().unwrap().device_bytes_sent, 42);
    let first = r.files.checkpoint_impact(&r.id, &all[0].id).unwrap();
    assert_eq!((first.device_bytes_sent, first.pending_actions), (42, 1));
}

#[test]
fn checkpoint_rollback_folds_writes_the_event_and_leaves_the_chat_alone() {
    let r = rig();
    r.user(1, "first");
    r.answer(1);
    r.user(2, "second");
    r.answer(2);
    r.files
        .after(EventType::ActionStarted, &json!({"sent_len": 5}));
    let chat = std::fs::read(r.dir().join(CHAT_FILE)).unwrap();
    let second = r.files.checkpoint_list(&r.id).unwrap()[1].id.clone();

    let done = r.files.rollback(&r.id, &second).unwrap();

    assert_eq!(
        (done.messages, done.tool_calls, done.device_bytes_sent),
        (2, 0, 5)
    );
    assert_eq!(std::fs::read(r.dir().join(CHAT_FILE)).unwrap(), chat);
    let last = r.events().pop().unwrap();
    assert_eq!(last["type"], "checkpoint.rollback");
    assert_eq!(last["actor"], "user");
    assert_eq!(last["payload"]["checkpoint_id"], second.as_str());
    assert_eq!(last["payload"]["skipped_messages"], 2);
    assert_eq!(last["payload"]["skipped_tool_calls"], 0);
    assert_eq!(last["payload"]["device_bytes_sent"], 5);
    assert_eq!(last["payload"]["pending_actions"], 0);
    let all = r.files.checkpoint_list(&r.id).unwrap();
    assert_eq!(all[1].skipped_through, Some(3));
    assert_eq!(
        serux_store::checkpoint::skipped_ranges(&to_store(&r)),
        [(2, 3)]
    );
}

fn to_store(r: &Rig) -> Vec<serux_store::checkpoint::Checkpoint> {
    serux_store::checkpoint::list(&r.dir())
}

#[test]
fn checkpoint_rollback_chain_stays_valid_and_needs_the_open_conversation() {
    let r = rig();
    r.user(1, "first");
    let first = r.files.checkpoint_list(&r.id).unwrap()[0].id.clone();

    assert_eq!(
        r.files.rollback("20200101-000000-aaaa", &first),
        Err(CommandError::NotOpen)
    );
    assert_eq!(
        r.files.rollback(&r.id, "cp-999999"),
        Err(CommandError::NotFound)
    );
    assert!(matches!(
        r.files.rollback(&r.id, "../x"),
        Err(CommandError::InvalidInput { .. })
    ));
    r.files.rollback(&r.id, &first).unwrap();
    assert!(serux_store::conversation_events::ConversationEvents::open(&r.dir(), &r.id).is_ok());
}

#[test]
fn checkpoint_one_inside_a_folded_range_cannot_be_rolled_back_to() {
    let r = rig();
    r.user(1, "first");
    r.answer(1);
    r.user(2, "second");
    let all = r.files.checkpoint_list(&r.id).unwrap();
    r.files.rollback(&r.id, &all[0].id).unwrap();

    let again = r.files.checkpoint_list(&r.id).unwrap();

    assert!(!again[0].skipped && again[1].skipped);
    assert!(matches!(
        r.files.checkpoint_check(&r.id, &all[1].id),
        Err(CommandError::InvalidInput { .. })
    ));
}

#[test]
fn checkpoint_the_numbers_come_back_after_the_conversation_is_opened_again() {
    let r = rig();
    r.user(1, "a");
    r.tool_result(1);
    r.files
        .after(EventType::ActionStarted, &json!({"sent_len": 9}));
    r.user(2, "b");
    r.files.release();

    let active = Active::open(r.dir(), &r.id, true).unwrap();
    r.files.swap(Some(active));
    r.user(3, "c");

    let last = r.files.checkpoint_list(&r.id).unwrap().pop().unwrap();
    assert_eq!(last.tool_call_count, 1);
    assert_eq!(last.message_count, 4);
    assert_eq!(last.device_bytes_sent, 9);
}

#[test]
fn checkpoint_the_file_holds_counters_and_no_message_text() {
    let r = rig();
    r.user(1, "the password is hunter2-secret");

    let text = std::fs::read_to_string(r.dir().join("checkpoints/cp-000001.json")).unwrap();

    assert!(!text.contains("hunter2"));
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v.as_object().unwrap().len(), 9);
}
