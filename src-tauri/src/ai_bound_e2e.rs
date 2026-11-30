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
use serux_agent::OpError;
use serux_llm::Reply;
use serux_store::meta::ConnectionConfig as Cfg;
use time::macros::datetime;

use super::super::{
    add_device_b, answer, completed_turns, private_endpoint, rig_with, user_text_of_request,
    Collect, Rig,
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
/// to end. The window's device is `device`.
fn turn_in(r: &Rig, k: &Key, events: &Collect, device: Option<&str>, text: &str) {
    let before = completed_turns(&events.0.lock().unwrap());
    let device = device.map(str::to_owned);
    r.ai.send_tab(k, text.into(), vec![], device, false)
        .expect("send");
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
    turn_in(&r, &ssh, &ev_ssh, Some("thor-a"), "use the serial line");
    turn_in(&r, &com, &ev_com, Some("thor-a"), "use ssh");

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

    turn_in(&r, &ssh, &events, Some("thor-a"), "try them all");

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

    turn_in(&r, &ssh, &events, Some("thor-a"), "what is open?");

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
    // The general conversation and the SSH tab each run the same command.
    r.send("show the big log").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let general = action_id_of(&tool_results(&r, 1)[0].1);
    let ssh = key(SSH_ID);
    let events = watch(&r, &ssh);
    turn_in(&r, &ssh, &events, Some("thor-a"), "show it here too");
    let own = action_id_of(&tool_results(&r, 3)[0].1);
    // A later turn starts a new list of actions; the earlier one stays its own.
    turn_in(&r, &ssh, &events, Some("thor-a"), "and now?");

    let env = r.ai.tab(&ssh).expect("tab").env.clone();
    let runner = AiExec::new(env, Arc::new(Plain), Arc::new(RefuseAll));
    let window = runner.read_output("thor-a", &read_back(&own));
    assert!(window.is_ok(), "{window:?}");
    let other = runner.read_output("thor-a", &read_back(&general));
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
    assert_eq!(context_ids(&r, &None).len(), 2, "the general one as before");
    turn_in(&r, &ssh, &events, Some("thor-a"), "what is this board?");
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
    turn_in(&r, &ssh, &events, Some("thor-a"), "first");
    assert!(user_text_of_request(&r, 0).contains("<serux_context>"));

    open_com(&r);
    turn_in(&r, &ssh, &events, Some("thor-a"), "second");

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

    turn_in(&r, &ssh, &events, Some("thor-b"), "which board?");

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

    let sent =
        r.ai.send_tab(&com, "hello".into(), vec![], Some("thor-a".into()), false);

    assert_eq!(sent, Err(OpError::Closed));
    assert!(r.adapter.requests().is_empty(), "nothing went to the model");
}
