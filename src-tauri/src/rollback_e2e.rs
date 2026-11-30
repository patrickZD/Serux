//! T147, DESIGN.md 4.9.2, 4.13.3, AC-30, AC-182, RL-25: a rollback over the real
//! app pieces. Only the model and the console are scripted. After it the console
//! has received nothing more, the audit has only grown, and the next request to
//! the model does not hold the folded entries.
//!
//! A child of `ai_exec_e2e`, so it reuses its console, rig and readers.

use std::sync::Arc;
use std::time::Duration;

use serux_agent::ResumeError;
use serux_console::testkit::FakeConsole;
use serux_llm::{ContentBlock, Reply};

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{attach, run_call, sent, CONSOLE};
use crate::ai_approve::RefuseAll;
use crate::checkpoint_commands::{run_rollback, RollbackError};

fn start(replies: Vec<Reply>, console: Arc<FakeConsole>) -> (Rig, Arc<FakeConsole>) {
    let r = rig_with(replies, Arc::new(RefuseAll));
    private_endpoint(&r);
    attach(&r, &console);
    r.bind(CONSOLE);
    (r, console)
}

fn say(r: &Rig, text: &str, turns: usize) {
    r.send(text).unwrap();
    assert!(r.until(|e| completed_turns(e) == turns), "turn {turns}");
}

fn id_of(r: &Rig) -> String {
    r.ai.active_id_for(&r.key()).expect("an open conversation")
}

/// Every text and tool result of one request's history, joined.
fn request_text(r: &Rig, index: usize) -> String {
    let req = &r.adapter.requests()[index];
    let mut out = String::new();
    for m in req.history.iter() {
        for b in &m.blocks {
            match b {
                ContentBlock::Text(t) => out.push_str(t.as_str()),
                ContentBlock::ToolResult { content, .. } => out.push_str(content.as_str()),
                _ => {}
            }
        }
        out.push('\n');
    }
    out
}

/// Three messages, the middle one with a command on the device.
fn three_messages() -> (Rig, Arc<FakeConsole>) {
    let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n");
    let (r, console) = start(
        vec![
            answer(),
            run_call("c1", "uname -a", None),
            answer(),
            answer(),
            answer(),
        ],
        console,
    );
    say(&r, "first question", 1);
    say(&r, "second question", 2);
    say(&r, "third question", 3);
    (r, console)
}

fn device_types(r: &Rig) -> Vec<String> {
    r.env
        .sessions
        .flush("thor-a", time::OffsetDateTime::now_utc())
        .expect("flush");
    std::fs::read_to_string(r.session.join("events.jsonl"))
        .expect("events")
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|e| e["type"].as_str().map(str::to_owned))
        .collect()
}

fn chat_text(r: &Rig) -> String {
    std::fs::read_to_string(r.conversation_dir().unwrap().join("chat.jsonl")).unwrap()
}

#[test]
fn rollback_e2e_the_console_gets_nothing_more_and_the_audit_only_grows() {
    let (r, console) = three_messages();
    let id = id_of(&r);
    let list = r.tab().files().checkpoint_list(&id).unwrap();
    assert!(list.len() >= 3, "a checkpoint per message: {list:?}");
    let written = console.written();
    let device_before = device_types(&r);
    let chat_before = chat_text(&r);
    let conv_before = r.lines("events.jsonl");

    let reply = run_rollback(r.tab().files(), &r.conv(), &id, &list[1].id).unwrap();

    assert!(reply.impact.messages >= 2, "{:?}", reply.impact);
    assert_eq!(console.written(), written, "no byte reached the console");
    assert!(sent(&console).contains("uname -a"), "the command stays run");
    assert_eq!(
        device_types(&r),
        device_before,
        "the device session's audit is untouched"
    );
    let conv_after = r.lines("events.jsonl");
    assert_eq!(conv_after.len(), conv_before.len() + 1);
    assert_eq!(&conv_after[..conv_before.len()], &conv_before[..]);
    let last = conv_after.last().unwrap();
    assert_eq!(last["type"], "checkpoint.rollback");
    assert_eq!(last["payload"]["checkpoint_id"], list[1].id.as_str());
    assert!(
        chat_text(&r).starts_with(&chat_before),
        "chat.jsonl only grows"
    );
}

#[test]
fn rollback_e2e_the_next_request_does_not_hold_the_folded_entries() {
    let (r, _console) = three_messages();
    let id = id_of(&r);
    let list = r.tab().files().checkpoint_list(&id).unwrap();
    run_rollback(r.tab().files(), &r.conv(), &id, &list[1].id).unwrap();

    say(&r, "fourth question", 4);

    let text = request_text(&r, r.adapter.requests().len() - 1);
    assert!(text.contains("first question"), "{text}");
    assert!(text.contains("fourth question"), "{text}");
    for gone in ["second question", "third question", "Linux thor"] {
        assert!(!text.contains(gone), "{gone} is still there: {text}");
    }
}

#[test]
fn rollback_e2e_a_point_inside_the_folded_range_is_refused() {
    let (r, _console) = three_messages();
    let id = id_of(&r);
    let list = r.tab().files().checkpoint_list(&id).unwrap();
    run_rollback(r.tab().files(), &r.conv(), &id, &list[1].id).unwrap();

    let again = run_rollback(r.tab().files(), &r.conv(), &id, &list[2].id);

    assert!(matches!(again, Err(RollbackError::Files(_))), "{again:?}");
}

#[test]
fn rollback_e2e_a_running_turn_refuses_with_busy_and_stop_makes_it_possible() {
    let console = FakeConsole::new().with_hang("uname -a", false);
    let (r, console) = start(
        vec![answer(), run_call("c1", "uname -a", None), answer()],
        console,
    );
    say(&r, "first question", 1);
    let id = id_of(&r);
    r.send("wait a while").unwrap();
    let reached = r.rt.block_on(async {
        for _ in 0..3000 {
            if sent(&console).contains("uname -a") {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    });
    assert!(reached, "the command never reached the console");
    let list = r.tab().files().checkpoint_list(&id).unwrap();
    let chat_before = chat_text(&r);

    let busy = run_rollback(r.tab().files(), &r.conv(), &id, &list[1].id);
    assert!(
        matches!(busy, Err(RollbackError::Resume(ResumeError::Busy))),
        "{busy:?}"
    );
    assert_eq!(
        r.lines("events.jsonl")
            .iter()
            .filter(|e| e["type"] == "checkpoint.rollback")
            .count(),
        0
    );
    assert_eq!(chat_text(&r), chat_before, "nothing was folded");

    let _ = r.ai.stop_for(&r.key(), false);
    let done = run_rollback(r.tab().files(), &r.conv(), &id, &list[1].id);
    assert!(done.is_ok(), "{done:?}");
}
