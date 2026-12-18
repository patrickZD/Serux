//! ADR-0062 B2, B3, B14, B17, AC-185: a conversation bound to one terminal tab
//! reads and acts on that connection only, over the real app pieces. The other
//! connection of the same device is a fake console (serial) or the test SSH
//! server (exec channel and shell); neither may receive a byte from it.
//!
//! A child of `ai_exec_e2e`, so it reuses its consoles, links and readers.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use serux_agent::actions::{ActionRunner, OutputFail};
use serux_agent::ports::Outbound;
use serux_agent::tools::{ReadActionOutput, NOT_THIS_CONVERSATION};
use serux_agent::{Card, OpError};
use serux_llm::Reply;
use serux_store::meta::ConnectionConfig as Cfg;
use time::macros::datetime;

use super::super::{
    add_device_b, answer, card, completed_turns, private_endpoint, rig_with,
    two_devices_with_records, user_text_of_request, Collect, Rig,
};
use super::audit_e2e::open_shell;
use super::{
    action_events, action_id_of, attach, attach_ssh, calls, console, sent, ssh_call, tool_results,
    Plain, CONSOLE, SSH_ID,
};
use crate::ai_approve::RefuseAll;
use crate::ai_commands::Env;
use crate::ai_exec::AiExec;
use crate::conversation_hub::Key;
use crate::device_session::NewConnection;
use crate::term_model::TermModel;

/// The connection of `thor-b` that `add_device_b` opens.
const OTHER_DEVICE: &str = "ssh:10-0-0-2";

fn key(id: &str) -> Key {
    Some(id.to_owned())
}

fn rig(replies: Vec<Reply>) -> Rig {
    let r = rig_with(replies, Arc::new(RefuseAll));
    private_endpoint(&r);
    r
}

/// The tab of `k`, made now, with a sink that collects its events.
fn watch(r: &Rig, k: &Key) -> Collect {
    let events = Collect::default();
    r.ai.attach_tab(k, Box::new(events.clone()))
        .expect("attach");
    events
}

/// Sends `text` into the tab of `k` as the window does and waits for the turn
/// to end.
fn turn_in(r: &Rig, k: &Key, events: &Collect, text: &str) {
    let before = completed_turns(&events.0.lock().unwrap());
    r.ai.send_tab(k, text.into(), vec![], false).expect("send");
    let ended = r.rt.block_on(async {
        for _ in 0..3000 {
            if completed_turns(&events.0.lock().unwrap()) > before {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    });
    assert!(ended, "the turn never ended");
}

/// `run_command`, `send_keys`, `wait_for` and `login` on `connection`, in one
/// answer.
fn every_exec_tool_on(connection: &str) -> Reply {
    let c = connection;
    let run =
        json!({"connection": c, "command": "uname -a", "purpose": "p", "expected_effect": "e"});
    let keys = json!({"connection": c, "purpose": "p", "keys": ["enter"]});
    let wait = json!({"connection": c, "quiet_ms": 50});
    let login = json!({"connection": c, "credential_ref": "thor-root"});
    calls(&[
        ("run", "run_command", run.to_string()),
        ("keys", "send_keys", keys.to_string()),
        ("wait", "wait_for", wait.to_string()),
        ("login", "login", login.to_string()),
    ])
}

/// The `tool` lines of the chat record of the tab's open conversation.
fn tool_lines(r: &Rig, k: &Key) -> Vec<Value> {
    let id = r.ai.active_id_for(k).expect("an open conversation");
    let path = r
        .env
        .home()
        .join("conversations")
        .join(id)
        .join("chat.jsonl");
    let text = std::fs::read_to_string(path).expect("chat record");
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["kind"] == "tool")
        .collect()
}

// ---- execution (B14) -----------------------------------------------------------

/// Every result of request `n` is the fixed refusal.
fn all_refused(r: &Rig, n: usize, expected: usize) {
    let results = tool_results(r, n);
    assert_eq!(results.len(), expected, "{results:?}");
    for (id, text, is_error) in &results {
        assert!(*is_error, "{id}: {text}");
        assert_eq!(text, NOT_THIS_CONVERSATION, "{id}");
    }
}

#[test]
fn run_command_send_keys_wait_for_login_refuse_another_connection_and_send_nothing() {
    let r = rig(vec![
        every_exec_tool_on(CONSOLE),
        answer(),
        every_exec_tool_on(SSH_ID),
        answer(),
    ]);
    let serial = console();
    attach(&r, &serial);
    let shell = console();
    let server = open_shell(&r, &shell);
    let typed_before = shell.written().len();
    let (ssh, com) = (key(SSH_ID), key(CONSOLE));
    let (ev_ssh, ev_com) = (watch(&r, &ssh), watch(&r, &com));

    // The SSH tab reaches for the serial line, the serial tab for SSH.
    turn_in(&r, &ssh, &ev_ssh, "use the serial line");
    turn_in(&r, &com, &ev_com, "use ssh");

    all_refused(&r, 1, 4);
    all_refused(&r, 3, 4);
    assert!(serial.written().is_empty(), "{:?}", sent(&serial));
    assert_eq!(shell.written().len(), typed_before, "{:?}", sent(&shell));
    assert!(server.seen.lock().unwrap().exec_requests.is_empty());
    // Refused before anything was proposed, as an unknown connection always
    // was: no `action.*` event; the result is in the conversation's record.
    assert!(action_events(&r).is_empty(), "{:?}", action_events(&r));
    for k in [&ssh, &com] {
        let lines = tool_lines(&r, k);
        assert_eq!(lines.len(), 4, "{lines:?}");
        for line in lines {
            assert_eq!(line["body"]["content"], NOT_THIS_CONVERSATION);
            assert_eq!(line["body"]["is_error"], true);
        }
    }
}

#[test]
fn an_unknown_connection_and_a_foreign_one_get_the_same_refusal() {
    let run = |c: &str| {
        json!({"connection": c, "command": "uname -a", "purpose": "p", "expected_effect": "e"})
            .to_string()
    };
    let keys = |c: &str| json!({"connection": c, "purpose": "p", "keys": ["enter"]}).to_string();
    let wait = |c: &str| json!({"connection": c, "quiet_ms": 50}).to_string();
    let login = |c: &str| json!({"connection": c, "credential_ref": "thor-root"}).to_string();
    let unknown = "com:nowhere";
    let screen = json!({"connection": CONSOLE, "view": "screen"}).to_string();
    let search = json!({"connection": CONSOLE, "pattern": "login"}).to_string();
    let reply = calls(&[
        ("same-device", "run_command", run(CONSOLE)),
        ("other-device", "run_command", run(OTHER_DEVICE)),
        ("unknown", "run_command", run(unknown)),
        ("keys", "send_keys", keys(unknown)),
        ("wait", "wait_for", wait(unknown)),
        ("login", "login", login(unknown)),
        // The read tools of the same turn give the same sentence (B2).
        ("read", "read_terminal", screen),
        ("search", "search_terminal", search),
    ]);
    let r = rig(vec![reply, answer()]);
    add_device_b(&r);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-b", OTHER_DEVICE));
    let serial = console();
    attach(&r, &serial);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);

    turn_in(&r, &ssh, &events, "try them all");

    all_refused(&r, 1, 8);
    assert!(serial.written().is_empty(), "{:?}", sent(&serial));
}

#[test]
fn list_connections_of_a_bound_tab_names_its_connection_only() {
    let list = calls(&[("list", "list_connections", "{}".to_owned())]);
    let r = rig(vec![list, answer()]);
    let serial = console();
    attach(&r, &serial);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);

    turn_in(&r, &ssh, &events, "what is open?");

    let (_, text, is_error) = &tool_results(&r, 1)[0];
    assert!(!is_error, "{text}");
    assert!(text.contains(SSH_ID), "{text}");
    assert!(!text.contains(CONSOLE), "{text}");
}

// ---- read_action_output (B17) ------------------------------------------------

fn read_back(id: &str) -> ReadActionOutput {
    ReadActionOutput {
        action_id: id.to_owned(),
        offset: 0,
        max_bytes: 100,
    }
}

#[test]
fn read_action_output_of_another_conversation_is_refused() {
    let r = rig(vec![
        ssh_call("g1", "cat /var/log/big"),
        answer(),
        ssh_call("t1", "cat /var/log/big"),
        answer(),
        answer(),
    ]);
    let _server = attach_ssh(&r);
    // Two conversations of the SSH tab, one after "new conversation", run the
    // same command. (The general conversation has no device to run it on.)
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);
    turn_in(&r, &ssh, &events, "show the big log");
    let earlier = action_id_of(&tool_results(&r, 1)[0].1);
    r.ai.conversation_for(&ssh).expect("tab").new_chat();
    turn_in(&r, &ssh, &events, "show it here too");
    let own = action_id_of(&tool_results(&r, 3)[0].1);
    // A later turn starts a new list of actions; the earlier one stays its own.
    turn_in(&r, &ssh, &events, "and now?");

    let env = r.ai.tab(&ssh).expect("tab").env.clone();
    let runner = AiExec::new(env, Arc::new(Plain), Arc::new(RefuseAll));
    let window = runner.read_output("thor-a", &read_back(&own));
    assert!(window.is_ok(), "{window:?}");
    let other = runner.read_output("thor-a", &read_back(&earlier));
    let missing = runner.read_output("thor-a", &read_back("act-000000000000"));
    assert_eq!(other.unwrap_err(), OutputFail::NoSuchAction);
    assert_eq!(missing.unwrap_err(), OutputFail::NoSuchAction);
}

// ---- context (B3) --------------------------------------------------------------

fn com_connection() -> NewConnection {
    NewConnection {
        id: CONSOLE.parse().unwrap(),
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

/// Adds the serial line to the device's session, as opening its tab does.
fn open_com(r: &Rig) {
    let snapshot = r.env.catalog.snapshot_of("thor-a").unwrap();
    r.env
        .sessions
        .open(
            &snapshot,
            com_connection(),
            datetime!(2026-11-22 10:01:00 UTC),
        )
        .unwrap();
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", CONSOLE));
}

fn context_ids(r: &Rig, k: &Key) -> Vec<String> {
    let tab = r.ai.tab(k).expect("tab");
    let info = tab.outbound.context(Some("thor-a")).expect("context");
    info.connections.into_iter().map(|c| c.id).collect()
}

#[test]
fn context_names_only_the_bound_connection() {
    let r = rig(vec![answer()]);
    open_com(&r);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);

    assert_eq!(context_ids(&r, &ssh), [SSH_ID]);
    // The general tab's outbound is not scoped to a connection; its
    // conversation never asks it about a device (`without_device`, B1).
    assert_eq!(context_ids(&r, &None).len(), 2, "unscoped outbound");
    turn_in(&r, &ssh, &events, "what is this board?");
    let text = user_text_of_request(&r, 0);
    assert!(text.contains(&format!("connection: id={SSH_ID}")), "{text}");
    assert!(!text.contains(CONSOLE), "{text}");
}

#[test]
fn another_connection_opening_adds_no_context_to_a_bound_tab() {
    let r = rig(vec![answer(), answer()]);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);
    turn_in(&r, &ssh, &events, "first");
    assert!(user_text_of_request(&r, 0).contains("<serux_context>"));

    open_com(&r);
    turn_in(&r, &ssh, &events, "second");

    let text = user_text_of_request(&r, 1);
    assert!(!text.contains("<serux_context>"), "{text}");
}

// ---- the device of a send (B2: the key decides, not the window) -------------

#[test]
fn a_bound_send_takes_the_device_of_its_connection_not_the_windows() {
    let r = rig(vec![answer()]);
    add_device_b(&r);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);

    turn_in(&r, &ssh, &events, "which board?");

    let text = user_text_of_request(&r, 0);
    assert!(text.contains("device: Thor A"), "{text}");
    assert!(
        !text.contains("Thor B") && !text.contains(OTHER_DEVICE),
        "{text}"
    );
}

#[test]
fn a_key_naming_a_closed_connection_is_refused_on_send() {
    let r = rig(vec![answer()]);
    open_com(&r);
    let com = key(CONSOLE);
    let _events = watch(&r, &com);
    // The connection is gone; the tab has not been closed yet.
    r.env.sessions.models().remove(CONSOLE);

    let sent = r.ai.send_tab(&com, "hello".into(), vec![], false);

    assert_eq!(sent, Err(OpError::Closed));
    assert!(r.adapter.requests().is_empty(), "nothing went to the model");
}

// ---- the general conversation (B1, AC-190) -------------------------------------

/// Every tool that touches a device, once each, on the serial line of `thor-a`.
fn every_device_tool() -> Reply {
    let c = CONSOLE;
    let run =
        json!({"connection": c, "command": "uname -a", "purpose": "p", "expected_effect": "e"});
    calls(&[
        ("list", "list_connections", "{}".to_owned()),
        (
            "read",
            "read_terminal",
            json!({"connection": c, "view": "screen"}).to_string(),
        ),
        (
            "search",
            "search_terminal",
            json!({"connection": c, "pattern": "login"}).to_string(),
        ),
        ("run", "run_command", run.to_string()),
        (
            "keys",
            "send_keys",
            json!({"connection": c, "purpose": "p", "keys": ["enter"]}).to_string(),
        ),
        (
            "wait",
            "wait_for",
            json!({"connection": c, "quiet_ms": 50}).to_string(),
        ),
        (
            "login",
            "login",
            json!({"connection": c, "credential_ref": "thor-root"}).to_string(),
        ),
        (
            "output",
            "read_action_output",
            json!({"action_id": "act-000000000000"}).to_string(),
        ),
    ])
}

#[test]
fn the_general_conversation_has_no_device_tools_whatever_the_window_sends() {
    let r = rig(vec![every_device_tool(), answer()]);
    let serial = console();
    attach(&r, &serial);

    // A device is named for the general conversation: it must not take it.
    r.ai.conversation()
        .send(
            "look at the board".into(),
            vec![],
            Some("thor-a".into()),
            false,
        )
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let results = tool_results(&r, 1);
    assert_eq!(results.len(), 8, "{results:?}");
    for (id, text, is_error) in &results {
        assert!(*is_error, "{id}: {text}");
        assert!(text.starts_with("错误：no_device。"), "{id}: {text}");
    }
    assert!(serial.written().is_empty(), "{:?}", sent(&serial));
    assert!(action_events(&r).is_empty(), "{:?}", action_events(&r));
    let text = user_text_of_request(&r, 0);
    assert!(
        !text.contains("<serux_context>"),
        "no device to name: {text}"
    );
}

#[test]
fn a_bound_list_connections_says_this_conversations_connection() {
    let list = calls(&[("list", "list_connections", "{}".to_owned())]);
    let r = rig(vec![list, answer()]);
    open_com(&r);
    let com = key(CONSOLE);
    let events = watch(&r, &com);

    turn_in(&r, &com, &events, "what is open?");

    let (_, text, is_error) = &tool_results(&r, 1)[0];
    assert!(!is_error, "{text}");
    assert!(text.starts_with("本对话的连接："), "{text}");
}

// ---- reference cards (B6) ------------------------------------------------------

/// Sends `text` with `cards` into the tab of `k` and waits for the turn.
fn quote_in(r: &Rig, k: &Key, events: &Collect, text: &str, cards: Vec<Card>) {
    let before = completed_turns(&events.0.lock().unwrap());
    r.ai.send_tab(k, text.into(), cards, false).expect("send");
    let ended = r.rt.block_on(async {
        for _ in 0..3000 {
            if completed_turns(&events.0.lock().unwrap()) > before {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    });
    assert!(ended, "the turn never ended");
}

#[test]
fn a_reference_card_still_reaches_the_model_from_the_general_conversation() {
    let r = rig(vec![answer()]);
    two_devices_with_records(&r);
    let quoted = Card::Record(card(Some("thor-a"), "ssh:10-0-0-1"));
    let events = watch(&r, &None);

    quote_in(&r, &None, &events, "what is this?", vec![quoted]);

    let text = user_text_of_request(&r, 0);
    assert!(
        text.contains("alpha-a") && text.contains("beta-a"),
        "{text}"
    );
    assert!(!text.contains("<serux_context>"), "{text}");
}

#[test]
fn a_bound_tab_can_quote_another_connection_by_reference() {
    let r = rig(vec![answer()]);
    two_devices_with_records(&r);
    open_com(&r);
    let com = key(CONSOLE);
    let events = watch(&r, &com);
    let cards = vec![
        // The SSH line of the same device, and a connection of `thor-b`.
        Card::Record(card(Some("thor-a"), "ssh:10-0-0-1")),
        Card::Record(card(Some("thor-b"), OTHER_DEVICE)),
    ];

    quote_in(&r, &com, &events, "compare these", cards);

    let text = user_text_of_request(&r, 0);
    assert!(
        text.contains("alpha-a") && text.contains("beta-a"),
        "{text}"
    );
    assert!(
        text.contains("alpha-b") && text.contains("beta-b"),
        "{text}"
    );
    // The context still names the bound connection only (B3).
    assert!(
        text.contains(&format!("connection: id={CONSOLE}")),
        "{text}"
    );
    assert!(!text.contains("connection: id=ssh:"), "{text}");
}

// ---- `@` links (ADR-0069) ----------------------------------------------------

/// A tab bound to `thor-a`'s SSH connection, `thor-b`'s connection open too.
fn linkable(replies: Vec<Reply>) -> (Rig, Key, Collect) {
    let r = rig(replies);
    add_device_b(&r);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-b", OTHER_DEVICE));
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);
    (r, ssh, events)
}

fn handle_of(r: &Rig, k: &Key) -> u32 {
    r.ai.default_chat_handle(k).expect("a chat")
}

#[test]
fn a_linked_connection_of_another_device_can_be_used_until_it_is_unlinked() {
    let read = json!({"connection": OTHER_DEVICE, "view": "screen"}).to_string();
    let reply = |id: &str| calls(&[(id, "read_terminal", read.clone())]);
    let (r, ssh, events) = linkable(vec![
        reply("a"),
        answer(),
        reply("b"),
        answer(),
        reply("c"),
        answer(),
    ]);
    let chat = handle_of(&r, &ssh);

    turn_in(&r, &ssh, &events, "before the link");
    r.ai.link(SSH_ID, chat, OTHER_DEVICE).expect("link");
    turn_in(&r, &ssh, &events, "after the link");
    r.ai.unlink(SSH_ID, chat, OTHER_DEVICE).expect("unlink");
    turn_in(&r, &ssh, &events, "after the unlink");

    let refused = |n: usize| tool_results(&r, n)[0].1 == NOT_THIS_CONVERSATION;
    assert!(refused(1), "refused before the link");
    assert!(
        !refused(3),
        "allowed once linked: {:?}",
        tool_results(&r, 3)
    );
    assert!(refused(5), "refused again after the unlink");
}

#[test]
fn a_link_has_limits_and_a_resumed_or_new_conversation_has_none() {
    let (r, ssh, _events) = linkable(vec![]);
    let chat = handle_of(&r, &ssh);
    use crate::conversation_hub::LinkError;

    assert_eq!(r.ai.link(SSH_ID, chat, SSH_ID), Err(LinkError::NotLinkable));
    assert_eq!(
        r.ai.link(SSH_ID, chat, "ssh:nowhere"),
        Err(LinkError::NotLinkable)
    );
    assert_eq!(
        r.ai.link(SSH_ID, chat, "pty:local-1"),
        Err(LinkError::NotLinkable)
    );
    assert_eq!(
        r.ai.link(SSH_ID, 99, OTHER_DEVICE),
        Err(LinkError::NoSuchChat)
    );
    r.ai.link(SSH_ID, chat, OTHER_DEVICE).expect("link");
    assert_eq!(
        r.ai.link(SSH_ID, chat, OTHER_DEVICE),
        Err(LinkError::NotLinkable)
    );
    assert_eq!(r.ai.linked_of(SSH_ID, chat), [OTHER_DEVICE]);
}

#[test]
fn closing_the_linked_tab_removes_the_link_from_other_conversations() {
    let (r, ssh, _events) = linkable(vec![]);
    let chat = handle_of(&r, &ssh);
    r.ai.link(SSH_ID, chat, OTHER_DEVICE).expect("link");

    crate::checkpoint_state::ActionObserver::connection_closed(r.ai.hub_for_test(), OTHER_DEVICE);

    assert!(r.ai.linked_of(SSH_ID, chat).is_empty());
}

#[test]
fn the_context_names_a_linked_connection_with_its_device() {
    let (r, ssh, events) = linkable(vec![answer(), answer()]);
    let chat = handle_of(&r, &ssh);
    turn_in(&r, &ssh, &events, "first");
    r.ai.link(SSH_ID, chat, OTHER_DEVICE).expect("link");

    turn_in(&r, &ssh, &events, "second");

    let text = user_text_of_request(&r, 1);
    assert!(
        text.contains(&format!("connection: id={OTHER_DEVICE}")),
        "{text}"
    );
    assert!(text.contains("linked_device="), "{text}");
}

#[test]
fn an_action_on_a_linked_connection_is_audited_on_its_device_with_the_linked_mark() {
    let run = json!({"connection": OTHER_DEVICE, "command": "uname -a", "purpose": "p", "expected_effect": "e"})
        .to_string();
    let (r, ssh, events) = linkable(vec![calls(&[("run", "run_command", run)]), answer()]);
    let other = console();
    open_other(&r, &other);
    let chat = handle_of(&r, &ssh);
    r.ai.link(SSH_ID, chat, OTHER_DEVICE).expect("link");

    turn_in(&r, &ssh, &events, "run it on the other device");

    r.env
        .sessions
        .flush("thor-b", time::OffsetDateTime::now_utc())
        .expect("flush");
    let dir = r
        .env
        .sessions
        .dir_of("thor-b")
        .expect("thor-b has a session");
    let text = std::fs::read_to_string(dir.join("events.jsonl")).expect("events");
    let proposed: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["type"] == "action.proposed")
        .collect();
    assert_eq!(proposed.len(), 1, "{text}");
    assert_eq!(proposed[0]["payload"]["linked"], true, "{text}");
    assert_eq!(proposed[0]["connection_id"], OTHER_DEVICE);
}

/// Opens `link` as the terminal `OTHER_DEVICE` of `thor-b`, with a shell prompt.
fn open_other(r: &Rig, link: &Arc<serux_console::testkit::FakeConsole>) {
    use serux_transport::ByteLink;
    let dynlink: Arc<dyn ByteLink> = link.clone();
    r.env
        .terminals
        .attach(OTHER_DEVICE, dynlink.clone(), Box::new(|| {}))
        .expect("attach");
    let session = r.env.terminals.get(OTHER_DEVICE).expect("session");
    let mut rx = dynlink.subscribe();
    let feed = session.clone();
    r.rt.spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            feed.note_output(&chunk.bytes);
        }
    });
    let model = TermModel::new("thor-b", OTHER_DEVICE);
    r.env.sessions.models().insert(Arc::clone(&model));
    r.rt.spawn(crate::term_model::run(
        dynlink,
        model,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    ));
    link.show_entry_prompt();
    super::wait_idle(r, &session);
}

/// Answers every card at once and keeps it.
#[derive(Default)]
struct Cards {
    asked: std::sync::Mutex<Vec<crate::ai_approve::Card>>,
}

impl crate::ai_approve::Approvals for Cards {
    fn ask<'a>(
        &'a self,
        card: crate::ai_approve::Card,
        _cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> serux_agent::web::BoxFuture<'a, crate::ai_approve::Answer> {
        let nonce = card.nonce.clone();
        self.asked.lock().unwrap().push(card);
        Box::pin(async move {
            crate::ai_approve::Answer::Approve {
                nonce,
                acknowledged: true,
                edited: None,
                remember: None,
            }
        })
    }
}

#[test]
fn the_mode_of_a_linked_device_applies_to_its_actions_only() {
    use serux_console::testkit::FakeConsole;
    use serux_types::permission::Mode;
    let run = |c: &str| {
        json!({"connection": c, "command": "mkdir /tmp/a", "purpose": "p", "expected_effect": "e"})
            .to_string()
    };
    let cards = Arc::new(Cards::default());
    let replies = vec![
        calls(&[
            ("own", "run_command", run(CONSOLE)),
            ("linked", "run_command", run(OTHER_DEVICE)),
        ]),
        answer(),
    ];
    let r = rig_with(replies, cards.clone());
    private_endpoint(&r);
    add_device_b(&r);
    let serial = FakeConsole::new().with_command("mkdir /tmp/a", "");
    attach(&r, &serial);
    let other = FakeConsole::new().with_command("mkdir /tmp/a", "");
    open_other(&r, &other);
    r.env.modes.set("thor-a", Mode::Auto);
    r.env.modes.set("thor-b", Mode::Ask);
    let com = key(CONSOLE);
    let events = watch(&r, &com);
    let chat = handle_of(&r, &com);
    r.ai.link(CONSOLE, chat, OTHER_DEVICE).expect("link");

    turn_in(&r, &com, &events, "run it on both");

    let asked = cards.asked.lock().unwrap();
    assert_eq!(
        asked.len(),
        1,
        "{:?}",
        asked
            .iter()
            .map(|c| c.action.connection.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(asked[0].action.connection, OTHER_DEVICE);
    assert_eq!(asked[0].linked_device.as_deref(), Some("Thor B"));
    drop(asked);
    // The own device is in `auto`: its R1 command ran without a card.
    assert!(sent(&serial).contains("mkdir"), "{:?}", sent(&serial));
    assert!(sent(&other).contains("mkdir"), "{:?}", sent(&other));
}

#[test]
fn the_person_typing_in_the_linked_terminal_holds_only_its_action() {
    use serux_console::testkit::FakeConsole;
    use std::sync::atomic::Ordering;
    let run = |c: &str| {
        json!({"connection": c, "command": "uname -a", "purpose": "p", "expected_effect": "e"})
            .to_string()
    };
    let replies = vec![
        calls(&[
            ("own", "run_command", run(CONSOLE)),
            ("linked", "run_command", run(OTHER_DEVICE)),
        ]),
        answer(),
    ];
    let r = rig(replies);
    add_device_b(&r);
    let serial = FakeConsole::new().with_command("uname -a", "Linux own");
    attach(&r, &serial);
    let other = FakeConsole::new().with_command("uname -a", "Linux other");
    open_other(&r, &other);
    let com = key(CONSOLE);
    let events = watch(&r, &com);
    let chat = handle_of(&r, &com);
    r.ai.link(CONSOLE, chat, OTHER_DEVICE).expect("link");
    r.env.dirty_wait_ms.store(200, Ordering::SeqCst);
    // The person typed in the linked terminal, not in the conversation's own.
    r.env
        .terminals
        .write_input(OTHER_DEVICE, b"ab".to_vec())
        .expect("input");

    turn_in(&r, &com, &events, "run it on both");

    let results = tool_results(&r, 1);
    let of = |id: &str| {
        results
            .iter()
            .find(|(call, _, _)| call == id)
            .expect("a result")
    };
    let own = of("own");
    let linked = of("linked");
    assert!(!own.2, "{own:?}");
    assert!(own.1.contains("succeeded"), "{}", own.1);
    assert!(linked.2, "{linked:?}");
    assert!(linked.1.contains("shell_dirty"), "{}", linked.1);
    assert!(sent(&serial).contains("uname -a"), "{:?}", sent(&serial));
    assert_eq!(sent(&other), "ab", "only what the person typed");
}
