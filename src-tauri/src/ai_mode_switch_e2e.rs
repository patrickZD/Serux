//! T180, DESIGN.md 4.9.17 (b), AC-218: a card open under `ask` is settled by the
//! switch of the mode. Only the model and the console are scripted. A child of
//! `ai_exec_e2e`, so it reuses its console, rig and readers.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_llm::Reply;
use serux_types::permission::Mode;

use super::super::{answer, private_endpoint, rig_with, Rig};
use super::{attach, calls, CONSOLE};
use crate::ai_approval::{ApprovalDesk, ApprovalEvent, Emit};
use crate::ai_suggest::switch_and_settle;

fn command(id: &'static str, line: &str) -> Reply {
    let input = serde_json::json!({
        "connection": CONSOLE,
        "command": line,
        "purpose": "try it",
        "expected_effect": "something happens",
        "rollback": "none needed",
    });
    calls(&[(id, "run_command", input.to_string())])
}

fn desk() -> (Arc<ApprovalDesk>, Arc<Mutex<Vec<ApprovalEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let emit: Emit = Arc::new(move |e| sink.lock().unwrap().push(e));
    (Arc::new(ApprovalDesk::new(emit)), seen)
}

fn wait_for(r: &Rig, what: &str, f: impl Fn() -> bool) {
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

fn audit(r: &Rig) -> Vec<serde_json::Value> {
    r.env
        .sessions
        .flush("thor-a", time::OffsetDateTime::now_utc())
        .expect("flush");
    std::fs::read_to_string(r.session.join("events.jsonl"))
        .expect("events")
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn of_type<'a>(events: &'a [serde_json::Value], t: &str) -> Vec<&'a serde_json::Value> {
    events.iter().filter(|e| e["type"] == t).collect()
}

fn start(
    line: &str,
    console: &Arc<FakeConsole>,
) -> (Rig, Arc<ApprovalDesk>, Arc<Mutex<Vec<ApprovalEvent>>>) {
    let (desk, seen) = desk();
    let r = rig_with(vec![command("c1", line), answer()], desk.clone());
    private_endpoint(&r);
    attach(&r, console);
    r.bind(CONSOLE);
    r.send("do it").unwrap();
    wait_for(&r, "the card", || {
        seen.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApprovalEvent::Open(_)))
    });
    (r, desk, seen)
}

#[test]
fn mode_switch_cards_an_r1_card_goes_when_the_mode_becomes_auto() {
    let console = FakeConsole::new().with_command("mkdir /tmp/a", "");
    let (r, desk, seen) = start("mkdir /tmp/a", &console);
    assert!(!String::from_utf8_lossy(&console.written()).contains("mkdir"));

    switch_and_settle(&r.ai, &desk, "thor-a", Mode::Auto).expect("switch");

    wait_for(&r, "the command to reach the console", || {
        String::from_utf8_lossy(&console.written()).contains("mkdir /tmp/a")
    });
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e, ApprovalEvent::Closed { .. })));
    let events = audit(&r);
    let approved = of_type(&events, "action.approved");
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0]["payload"]["by"], "mode_switch");
    // The approval is on the record before the bytes (RL-10).
    let pos = |t: &str| events.iter().position(|e| e["type"] == t).unwrap();
    assert!(pos("mode.changed") < pos("action.approved"));
    assert!(pos("action.approved") < pos("action.started"));
}

#[test]
fn mode_switch_cards_a_card_is_refused_when_the_mode_becomes_observe() {
    let console = FakeConsole::new().with_command("mkdir /tmp/a", "");
    let (r, desk, _seen) = start("mkdir /tmp/a", &console);

    switch_and_settle(&r.ai, &desk, "thor-a", Mode::Observe).expect("switch");

    wait_for(&r, "the refusal", || {
        !of_type(&audit(&r), "action.rejected").is_empty()
    });
    assert!(!String::from_utf8_lossy(&console.written()).contains("mkdir"));
    assert!(of_type(&audit(&r), "action.approved").is_empty());
}

#[test]
fn mode_switch_cards_an_r2_card_stays_when_the_mode_becomes_auto() {
    let console = FakeConsole::new().with_command("rm -rf /tmp/x", "");
    let (r, desk, _seen) = start("rm -rf /tmp/x", &console);

    switch_and_settle(&r.ai, &desk, "thor-a", Mode::Auto).expect("switch");

    assert_eq!(desk.open_cards(&Some(CONSOLE.to_owned())).len(), 1);
    assert!(!String::from_utf8_lossy(&console.written()).contains("rm -rf"));
}

#[test]
fn mode_switch_cards_a_u_card_goes_when_the_mode_becomes_auto() {
    // T180 (maintainer 2026-12-03): auto runs what the table cannot class as well.
    let console = FakeConsole::new().with_command("frobnicate now", "");
    let (r, desk, _seen) = start("frobnicate now", &console);

    switch_and_settle(&r.ai, &desk, "thor-a", Mode::Auto).expect("switch");

    wait_for(&r, "the command to reach the console", || {
        String::from_utf8_lossy(&console.written()).contains("frobnicate now")
    });
    let events = audit(&r);
    let approved = of_type(&events, "action.approved");
    assert_eq!(approved[0]["payload"]["by"], "mode_switch");
}
