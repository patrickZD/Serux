//! ADR-0062 B1 to B5, B8, B18: one conversation per terminal tab, over the real
//! app pieces. Only the model is scripted. A child of `ai_commands::tests`, so
//! it reuses the rig, the scripted provider and the collecting sink.

use std::time::Duration;

use serux_agent::ports::EventSink;
use serux_agent::{AiEvent, EventBody, Phase};
use serux_llm::{Reply, StreamEvent};
use serux_store::meta::ConnectionConfig as Cfg;
use time::macros::datetime;
use time::OffsetDateTime;

use super::{answer, completed_turns, rig_with, Collect, Rig};
use crate::ai_commands::Env;
use crate::audit_queue::{AuditEntry, AuditSink, NO_DEVICE};
use crate::conversation_hub::{Key, KeyError};
use crate::device_session::NewConnection;
use crate::term_model::TermModel;

const SSH: &str = "ssh:10-0-0-1";
const COM: &str = "com:com5";

pub(super) fn key(id: &str) -> Key {
    Some(id.to_owned())
}

/// A sink that has an id, so `ai_detach` can find it.
struct IdSink(u32, Collect);

impl EventSink for IdSink {
    fn send(&self, e: &AiEvent) -> bool {
        self.1.send(e)
    }
    fn id(&self) -> Option<u32> {
        Some(self.0)
    }
}

pub(super) fn com_connection() -> NewConnection {
    NewConnection {
        id: COM.parse().unwrap(),
        display_name: "COM5".into(),
        config: Cfg::Serial {
            port: "COM5".into(),
            baud: 115_200,
            data_bits: 8,
            parity: "none".into(),
            stop_bits: "1".into(),
            flow: "none".into(),
        },
    }
}

/// The rig with two open connections of `thor-a`, both with a terminal model,
/// and the hub heard by the device sessions (as `lib.rs` wires it).
pub(super) fn two_tabs(replies: Vec<Reply>) -> Rig {
    two_tabs_with(replies, std::sync::Arc::new(crate::ai_approve::RefuseAll))
}

/// As `two_tabs`, with `approvals` answering the cards.
pub(super) fn two_tabs_with(
    replies: Vec<Reply>,
    approvals: std::sync::Arc<dyn crate::ai_approve::Approvals>,
) -> Rig {
    let r = rig_with(replies, approvals);
    let snapshot = r.env.catalog.snapshot_of("thor-a").unwrap();
    r.env
        .sessions
        .open(
            &snapshot,
            com_connection(),
            datetime!(2026-11-22 10:01:00 UTC),
        )
        .unwrap();
    for id in [SSH, COM] {
        r.env.sessions.models().insert(TermModel::new("thor-a", id));
    }
    r.env.sessions.set_action_observer(r.ai.observer());
    r
}

pub(super) fn wait(r: &Rig, what: &str, f: impl Fn() -> bool) {
    let ok = r.rt.block_on(async {
        for _ in 0..3000 {
            if f() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    });
    assert!(ok, "never happened: {what}");
}

/// Attach a collecting sink to `k` and return it.
pub(super) fn watch(r: &Rig, k: &Key) -> Collect {
    let events = Collect::default();
    r.ai.attach_tab(k, Box::new(events.clone())).unwrap();
    events
}

pub(super) fn say(r: &Rig, k: &Key, text: &str) {
    r.ai.send_tab(k, text.into(), vec![], false).unwrap();
}

pub(super) fn say_and_finish(r: &Rig, k: &Key, events: &Collect, text: &str) {
    let before = completed_turns(&events.0.lock().unwrap());
    say(r, k, text);
    wait(r, "the turn", || {
        completed_turns(&events.0.lock().unwrap()) > before
    });
}

pub(super) fn phase_of(r: &Rig, k: &Key) -> Phase {
    let conversation = r.ai.conversation_for(k).expect("tab");
    conversation.attach(Box::new(Collect::default())).phase
}

pub(super) fn hang() -> Reply {
    Reply::Hang(vec![StreamEvent::TextDelta("thinking".into())])
}

#[test]
fn two_tabs_have_separate_conversations_and_files() {
    let r = two_tabs(vec![answer(), answer()]);
    let (a, b) = (key(SSH), key(COM));
    let (ev_a, ev_b) = (watch(&r, &a), watch(&r, &b));
    say_and_finish(&r, &a, &ev_a, "question for ssh");
    say_and_finish(&r, &b, &ev_b, "question for com");

    let (id_a, id_b) = (r.ai.active_id_for(&a), r.ai.active_id_for(&b));
    assert!(id_a.is_some() && id_b.is_some());
    assert_ne!(id_a, id_b);
    assert_eq!(r.ai.active_id_for(&None), None, "the general one is unused");
    let dirs = std::fs::read_dir(r.env.home().join("conversations"))
        .unwrap()
        .count();
    assert_eq!(dirs, 2);
}

#[test]
fn an_unknown_key_is_refused_and_creates_nothing() {
    let r = two_tabs(vec![]);
    let err =
        r.ai.attach_tab(&key("ssh:99-9-9-9"), Box::new(Collect::default()))
            .unwrap_err();
    assert_eq!(err, KeyError::UnknownConnection);
    let sent =
        r.ai.send_tab(&key("ssh:99-9-9-9"), "hi".into(), vec![], false);
    assert_eq!(sent, Err(serux_agent::OpError::Closed));
    assert!(r.ai.conversation_for(&key("ssh:99-9-9-9")).is_none());
    assert_eq!(r.ai.open_keys(), vec![None]);
    assert!(!r.env.home().join("conversations").exists());
}

#[test]
fn none_key_is_the_general_conversation() {
    let r = two_tabs(vec![answer()]);
    let events = watch(&r, &None);
    // The old entry point and the keyed one are the same conversation.
    r.ai.conversation()
        .send("hi".into(), vec![], None, false)
        .unwrap();
    wait(&r, "the turn", || {
        completed_turns(&events.0.lock().unwrap()) == 1
    });
    assert!(r.ai.active_id_for(&None).is_some());
    assert_eq!(r.ai.open_keys(), vec![None]);
}

#[test]
fn a_local_shell_key_is_refused() {
    let r = two_tabs(vec![]);
    for id in ["local:1", "local-1", "", "thor-a"] {
        let got = r.ai.attach_tab(&key(id), Box::new(Collect::default()));
        assert_eq!(got.unwrap_err(), KeyError::UnknownConnection, "{id}");
    }
    assert_eq!(r.ai.open_keys(), vec![None]);
}

// A tab that was used and then closed leaves its conversation in the history, free. Opening the
// connection again and picking that conversation must work: nothing holds it any more
// (2026-12-04: the history said "open in another tab" with a single tab on screen).
#[test]
fn a_conversation_of_a_closed_tab_can_be_resumed_into_the_reopened_tab() {
    let r = two_tabs(vec![answer()]);
    let a = key(SSH);
    let events = watch(&r, &a);
    say_and_finish(&r, &a, &events, "first");
    let id = r.ai.active_id_for(&a).expect("open");

    r.ai.close(&a);
    assert!(r.ai.conversation_for(&a).is_none());

    let got = r.ai.resume(&a, &id, None, &[]);
    assert!(got.is_ok(), "{got:?}");
    assert_eq!(r.ai.active_id_for(&a).as_deref(), Some(id.as_str()));
}

// The same conversation resumed into the tab that already has it open is not "elsewhere".
#[test]
fn resuming_the_conversation_the_tab_already_has_is_not_in_use() {
    let r = two_tabs(vec![answer()]);
    let a = key(SSH);
    let events = watch(&r, &a);
    say_and_finish(&r, &a, &events, "first");
    let id = r.ai.active_id_for(&a).expect("open");

    let got = r.ai.resume(&a, &id, None, &[]);
    assert!(got.is_ok(), "{got:?}");
}

// A general conversation that is answering still counts: two writers would break the event chain.
#[test]
fn a_conversation_the_general_one_is_answering_in_is_in_use_for_a_tab() {
    let r = two_tabs(vec![hang()]);
    let _events = watch(&r, &None);
    r.ai.conversation()
        .send("hi".into(), vec![], None, false)
        .unwrap();
    wait(&r, "the turn runs", || r.ai.active_id_for(&None).is_some());
    let id = r.ai.active_id_for(&None).expect("open");

    let got = r.ai.resume(&key(SSH), &id, None, &[]);
    assert!(
        matches!(
            got,
            Err(crate::conversation_commands::ResumeRefusal::Files(_))
        ),
        "{got:?}"
    );
    assert_eq!(r.ai.active_id_for(&None), Some(id), "general kept it");
}

#[test]
fn ai_close_stops_drops_and_keeps_the_record() {
    let r = two_tabs(vec![hang()]);
    let a = key(SSH);
    let events = watch(&r, &a);
    say(&r, &a, "a long one");
    wait(&r, "the turn runs", || r.ai.active_id_for(&a).is_some());
    let id = r.ai.active_id_for(&a).expect("open");

    r.ai.close(&a);

    assert!(r.ai.conversation_for(&a).is_none());
    assert_eq!(r.ai.open_keys(), vec![None]);
    let chat = r
        .env
        .home()
        .join("conversations")
        .join(&id)
        .join("events.jsonl");
    assert!(chat.exists(), "the record stays in the history");
    let stopped = events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e.body, EventBody::TurnStopped { .. }));
    assert!(stopped, "the turn was stopped before the tab went");
}

#[test]
fn ai_close_is_idempotent_and_a_dead_key_can_be_stopped() {
    let r = two_tabs(vec![hang()]);
    let a = key(SSH);
    watch(&r, &a);
    say(&r, &a, "a long one");
    wait(&r, "the turn runs", || phase_of(&r, &a) != Phase::Idle);
    // The connection died, but its tab is still in the hub: stop still works.
    r.env.sessions.models().remove(SSH);
    let _ = r.ai.stop_for(&a, false);
    assert_eq!(phase_of(&r, &a), Phase::Idle);

    r.ai.close(&a);
    r.ai.close(&a);
    r.ai.close(&None);
    assert!(r.ai.stop_for(&a, false).is_empty());
    assert_eq!(r.ai.open_keys(), vec![None], "the general one never closes");
}

#[test]
fn closing_a_connection_drops_its_tab() {
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);

    let id = SSH.parse().unwrap();
    r.env
        .sessions
        .close("thor-a", &id, OffsetDateTime::now_utc())
        .unwrap();

    assert!(r.ai.conversation_for(&a).is_none());
    assert!(r.ai.conversation_for(&b).is_some());
}

#[test]
fn a_reopened_connection_gets_a_new_conversation_id() {
    let r = two_tabs(vec![answer(), answer()]);
    let a = key(SSH);
    let events = watch(&r, &a);
    say_and_finish(&r, &a, &events, "first");
    let first = r.ai.active_id_for(&a).expect("open");

    let id: serux_types::ids::ConnectionId = SSH.parse().unwrap();
    let now = OffsetDateTime::now_utc();
    r.env.sessions.close("thor-a", &id, now).unwrap();
    let snapshot = r.env.catalog.snapshot_of("thor-a").unwrap();
    r.env.sessions.open(&snapshot, super::conn(), now).unwrap();
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH));

    let events = watch(&r, &a);
    say_and_finish(&r, &a, &events, "second");
    let second = r.ai.active_id_for(&a).expect("open");
    assert_ne!(first, second);
}

#[test]
fn events_go_only_to_the_channels_of_their_tab() {
    let r = two_tabs(vec![answer()]);
    let (a, b) = (key(SSH), key(COM));
    let (ev_a, ev_b) = (watch(&r, &a), watch(&r, &b));
    say_and_finish(&r, &a, &ev_a, "only for a");
    assert!(!ev_a.0.lock().unwrap().is_empty());
    assert!(ev_b.0.lock().unwrap().is_empty(), "b heard nothing");
}

#[test]
fn stop_in_one_tab_leaves_the_other_running() {
    let r = two_tabs(vec![hang(), hang()]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    say(&r, &a, "long a");
    wait(&r, "a runs", || phase_of(&r, &a) != Phase::Idle);
    say(&r, &b, "long b");
    wait(&r, "b runs", || phase_of(&r, &b) != Phase::Idle);

    let _ = r.ai.stop_for(&a, false);

    assert_eq!(phase_of(&r, &a), Phase::Idle);
    assert_ne!(phase_of(&r, &b), Phase::Idle, "b is still running");
    let _ = r.ai.stop_for(&b, false);
}

#[test]
fn ai_detach_removes_the_channel_from_whichever_tab_has_it() {
    let r = two_tabs(vec![answer(), answer()]);
    let (a, b) = (key(SSH), key(COM));
    let (lost_a, lost_b) = (Collect::default(), Collect::default());
    r.ai.attach_tab(&a, Box::new(IdSink(7, lost_a.clone())))
        .unwrap();
    r.ai.attach_tab(&b, Box::new(IdSink(8, lost_b.clone())))
        .unwrap();
    let (kept_a, kept_b) = (watch(&r, &a), watch(&r, &b));

    r.ai.detach(7);
    r.ai.detach(8);
    say_and_finish(&r, &a, &kept_a, "to a");
    say_and_finish(&r, &b, &kept_b, "to b");

    assert!(lost_a.0.lock().unwrap().is_empty());
    assert!(lost_b.0.lock().unwrap().is_empty());
}

#[test]
fn device_setting_audit_goes_to_the_most_recently_used_tab() {
    let r = two_tabs(vec![answer(), answer()]);
    let (a, b) = (key(SSH), key(COM));
    let (ev_a, ev_b) = (watch(&r, &a), watch(&r, &b));
    say_and_finish(&r, &a, &ev_a, "to a");
    say_and_finish(&r, &b, &ev_b, "to b");
    let sink = r.ai.audit_sink();

    write_setting(&*sink);
    assert_eq!(setting_events(&r, &b), 1, "b was used last");
    assert_eq!(setting_events(&r, &a), 0);

    watch(&r, &a);
    write_setting(&*sink);
    assert_eq!(setting_events(&r, &a), 1, "a is the latest now");
    assert_eq!(setting_events(&r, &b), 1);
}

#[test]
fn device_setting_audit_is_refused_while_no_conversation_is_open() {
    let r = two_tabs(vec![]);
    let got = r.ai.audit_sink().append(NO_DEVICE, setting_entry());
    assert!(matches!(
        got,
        Err(crate::audit_queue::AuditError::NoSession)
    ));
}

fn setting_entry() -> AuditEntry {
    AuditEntry {
        ts: OffsetDateTime::now_utc(),
        event_type: serux_types::event::EventType::RedactionChanged,
        actor: serux_types::event::Actor::User,
        payload: serde_json::json!({"marker": "setting"}),
    }
}

fn write_setting(sink: &dyn AuditSink) {
    sink.append("thor-a", setting_entry()).unwrap();
}

/// How many device-setting events the conversation of `k` recorded.
fn setting_events(r: &Rig, k: &Key) -> usize {
    let id = r.ai.active_id_for(k).expect("open");
    let path = r
        .env
        .home()
        .join("conversations")
        .join(id)
        .join("events.jsonl");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines()
        .filter(|l| l.contains("\"marker\":\"setting\""))
        .count()
}

#[path = "tab_scope_tests.rs"]
mod tab_scope_tests;

#[path = "multi_chat_tests.rs"]
mod multi_chat_tests;
