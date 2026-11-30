//! T142, DESIGN.md 4.7.4, 4.7.5, AC-169, RL-05: Stop with a card open and with a
//! command running, over the real app pieces. Only the model and the console are
//! scripted. A child of `ai_exec_e2e`, so it reuses its console, rig and readers.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serux_console::testkit::FakeConsole;
use serux_llm::Reply;

use super::super::{answer, private_endpoint, rig_with, Rig};
use super::{attach, calls, CONSOLE};
use crate::ai_approval::{ApprovalDesk, ApprovalEvent, Emit};

/// The window must hear of a stop in this long (`<STOP_LATENCY_MS>`).
const STOP_LATENCY: Duration = Duration::from_millis(200);

fn command(id: &'static str, line: &str) -> Reply {
    let input = serde_json::json!({
        "connection": CONSOLE,
        "command": line,
        "purpose": "try it",
        "expected_effect": "something happens",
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

fn start_with(replies: Vec<Reply>, console: Arc<FakeConsole>, desk: Arc<ApprovalDesk>) -> Rig {
    let r = rig_with(replies, desk);
    private_endpoint(&r);
    attach(&r, &console);
    r.bind(CONSOLE);
    r
}

#[test]
fn stop_latency_a_card_that_waits_is_cancelled_and_nothing_is_sent() {
    let (desk, seen) = desk();
    let console = FakeConsole::new().with_command("mkdir /tmp/a", "");
    let r = start_with(
        vec![command("c1", "mkdir /tmp/a"), answer()],
        console.clone(),
        desk,
    );
    r.send("make a folder").unwrap();
    wait_for(&r, "the card", || {
        seen.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApprovalEvent::Open(_)))
    });
    let asked = r.adapter.requests().len();

    let started = Instant::now();
    let list = r.ai.stop_for(&r.key(), false);
    assert!(started.elapsed() < STOP_LATENCY, "{:?}", started.elapsed());

    wait_for(&r, "the card to close", || {
        seen.lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApprovalEvent::Closed { .. }))
    });
    assert!(!String::from_utf8_lossy(&console.written()).contains("mkdir"));
    assert_eq!(
        r.adapter.requests().len(),
        asked,
        "stop does not need the model"
    );
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].group, list[0].command.as_str()),
        ("not_executed", "mkdir /tmp/a")
    );

    let events = audit(&r);
    let finished = of_type(&events, "action.finished");
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["payload"]["status"], "cancelled");
    let stop = of_type(&events, "stop");
    assert_eq!(stop.len(), 1);
    assert_eq!(stop[0]["payload"]["interrupt"], false);
    assert_eq!(stop[0]["payload"]["cancelled"].as_array().unwrap().len(), 1);
}

#[test]
fn stop_latency_a_running_command_is_unknown_and_the_connection_goes_back_to_the_person() {
    let (desk, _seen) = desk();
    let console = FakeConsole::new().with_hang("uname -a", false);
    let r = start_with(
        vec![command("c1", "uname -a"), answer()],
        console.clone(),
        desk,
    );
    r.send("wait a while").unwrap();
    wait_for(&r, "the command to reach the console", || {
        String::from_utf8_lossy(&console.written()).contains("uname -a")
    });

    let started = Instant::now();
    let list = r.ai.stop_for(&r.key(), false);
    assert!(started.elapsed() < STOP_LATENCY, "{:?}", started.elapsed());

    assert_eq!(
        (list[0].group, list[0].command.as_str()),
        ("unknown", "uname -a")
    );
    wait_for(&r, "the lease to be released", || {
        r.env
            .terminals
            .lease_view(CONSOLE)
            .is_some_and(|l| l.holder == "user")
    });
    assert!(
        !console.written().contains(&0x03),
        "no interrupt unless asked for"
    );
    let events = audit(&r);
    let finished = of_type(&events, "action.finished");
    assert_eq!(finished.len(), 1, "{events:?}");
    assert_eq!(finished[0]["payload"]["status"], "unknown");
    assert_eq!(
        of_type(&events, "stop")[0]["payload"]["unknown"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn stop_latency_stop_and_interrupt_sends_ctrl_c_to_the_running_command() {
    let (desk, _seen) = desk();
    let console = FakeConsole::new().with_hang("uname -a", false);
    let r = start_with(
        vec![command("c1", "uname -a"), answer()],
        console.clone(),
        desk,
    );
    r.send("wait a while").unwrap();
    wait_for(&r, "the command to reach the console", || {
        String::from_utf8_lossy(&console.written()).contains("uname -a")
    });

    let _ = r.ai.stop_for(&r.key(), true);

    assert!(
        console.written().contains(&0x03),
        "Ctrl-C reached the console"
    );
    let events = audit(&r);
    assert_eq!(of_type(&events, "stop")[0]["payload"]["interrupt"], true);
}
