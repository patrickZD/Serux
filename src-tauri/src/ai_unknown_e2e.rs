//! T150, AC-05 (v0.3), RL-09, DESIGN.md 3.5: the connection goes away while a
//! command of the model runs. On each channel the way it goes differs: the test
//! SSH server drops the connection during an exec, the fake console on the
//! serial line is cut, the in-memory link behind an SSH shell is closed. Each
//! time the action ends `unknown`: in the audit, in the result the model gets,
//! and on the tool card the window shows. None of them says it succeeded.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig; the bench is `audit_e2e`'s.

use std::sync::Arc;

use serde_json::Value;
use serux_agent::events::{Item, ToolState};
use serux_agent::{AiEvent, EventBody};
use serux_console::testkit::FakeConsole;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, MemLink};

use super::super::{answer, completed_turns, Rig};
use super::audit_e2e::{action_log, bench, command_call, desk, wait, Bench, Way};
use super::{attach_link, tool_results, wait_idle, SSH_ID};
use crate::exec_e2e::STREAM;

type ToolCard = (ToolState, String, String);

fn card_of(item: Item) -> Option<ToolCard> {
    match item {
        Item::ToolCall {
            state,
            summary,
            result,
            ..
        } => Some((state, summary, result)),
        _ => None,
    }
}

/// The tool card as the window last received it, and as the conversation
/// snapshot (what a window that opens now loads) holds it.
fn tool_cards(r: &Rig) -> Vec<ToolCard> {
    let events = r.events.0.lock().unwrap().clone();
    let last = events
        .into_iter()
        .filter_map(|e: AiEvent| match e.body {
            EventBody::ItemCompleted { item } => card_of(item),
            _ => None,
        })
        .next_back();
    let snapshot = r.ai.conversation().snapshot().items;
    last.into_iter()
        .chain(snapshot.into_iter().filter_map(card_of))
        .collect()
}

/// RL-09 on all three sides: the audit, the model, the window.
fn assert_unknown_everywhere(b: &Bench, reason: Option<&str>) {
    assert!(b.r.until(|e| completed_turns(e) == 1), "{:?}", b.way);
    let events = action_log(&b.r);
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(types.last(), Some(&"action.finished"), "{types:?}");
    assert!(types.contains(&"action.started"), "bytes went out first");
    let end: &Value = &events[events.len() - 1]["payload"];
    assert_eq!(end["status"], "unknown", "{end}");
    assert!(end["exit_code"].is_null(), "no exit code was seen: {end}");
    if let Some(why) = reason {
        assert_eq!(end["reason"], why, "{end}");
    }

    let model = &tool_results(&b.r, 1)[0].1;
    assert!(model.contains("状态：unknown"), "{model}");
    assert!(model.contains("退出码：不可得"), "{model}");
    assert!(!model.contains("succeeded"), "{model}");

    let cards = tool_cards(&b.r);
    assert!(cards.len() >= 2, "the event and the snapshot: {cards:?}");
    for (state, summary, result) in &cards {
        assert_ne!(*state, ToolState::Running, "the card is not left running");
        assert_eq!(summary, "unknown", "{cards:?}");
        assert!(!result.contains("succeeded"), "{result}");
    }
}

#[test]
fn unknown_e2e_the_ssh_server_drops_the_connection_during_an_exec() {
    let d = desk();
    let replies = vec![command_call(Way::Exec, "c1", STREAM), answer()];
    let b = bench(Way::Exec, replies, d.desk.clone(), FakeConsole::new());
    b.r.send("follow the log").unwrap();

    assert_unknown_everywhere(&b, None);
    let seen = b.server.as_ref().expect("server").seen.lock().unwrap();
    assert_eq!(seen.exec_requests, [STREAM], "the command did start");
    drop(seen);
    let model = &tool_results(&b.r, 1)[0].1;
    assert!(model.contains("half"), "what came before the drop: {model}");
}

#[test]
fn unknown_e2e_the_fake_console_is_cut_while_a_serial_command_runs() {
    let d = desk();
    let console = FakeConsole::new().with_hang(STREAM, false);
    let replies = vec![command_call(Way::Serial, "c1", STREAM), answer()];
    let b = bench(Way::Serial, replies, d.desk.clone(), console.clone());
    b.r.send("follow the log").unwrap();
    let typed = console.clone();
    wait(&b.r, "the command on the line", move || {
        String::from_utf8_lossy(&typed.written()).contains(STREAM)
    });

    console.disconnect();

    assert_unknown_everywhere(&b, Some("link_closed"));
    assert_lease_back(&b, super::CONSOLE);
}

#[test]
fn unknown_e2e_the_memory_link_behind_an_ssh_shell_is_closed_mid_command() {
    let d = desk();
    let replies = vec![command_call(Way::Terminal, "c1", STREAM), answer()];
    // The SSH connection of the bench, with an in-memory link as its shell.
    let b = bench(Way::Exec, replies, d.desk.clone(), FakeConsole::new());
    let shell = MemLink::new(ConsoleMode::Silent);
    let link: Arc<dyn ByteLink> = shell.clone();
    let session = attach_link(&b.r, SSH_ID, link);
    shell.push_rx(b"root@thor:~# ");
    wait_idle(&b.r, &session);
    b.r.send("follow the log").unwrap();
    let typed = shell.clone();
    wait(&b.r, "the command in the shell", move || {
        String::from_utf8_lossy(&typed.written()).contains(STREAM)
    });

    shell.disconnect();

    assert_unknown_everywhere(&b, Some("link_closed"));
    assert_lease_back(&b, SSH_ID);
    let events = action_log(&b.r);
    assert_eq!(events[0]["payload"]["channel"], "terminal");
}

/// The console cannot be trusted to be at a prompt, so the person has it again.
fn assert_lease_back(b: &Bench, id: &str) {
    let terminals = &b.r.env.terminals;
    let holder = terminals.lease_view(id).map(|l| l.holder);
    assert_eq!(holder, Some("user"));
}
