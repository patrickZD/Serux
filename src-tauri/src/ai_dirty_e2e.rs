//! DESIGN.md 4.6.3, AC-165, RL-10: a command waits while the person has typed an
//! unfinished line (`shell_dirty`), over the real app pieces. Only the model, the
//! console and the person are scripted. The wait is shortened through
//! `Env::dirty_wait`. A child of `ai_exec_e2e`, so it reuses its console and rig.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serux_console::ConsoleState;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{action_events, attach, attach_ssh, console, run_call, sent, ssh_call, start};
use super::{tool_results, CONSOLE, SSH_ID};
use crate::ai_approve::RefuseAll;

/// The person typed `ab` and has not pressed Enter.
fn type_unfinished_line(r: &Rig) {
    r.env
        .terminals
        .write_input(CONSOLE, b"ab".to_vec())
        .expect("input");
    let session = r.env.terminals.get(CONSOLE).expect("session");
    assert_eq!(session.console_state(), ConsoleState::ShellDirty);
}

fn set_wait(r: &Rig, ms: u64) {
    r.env.dirty_wait_ms.store(ms, Ordering::SeqCst);
}

/// After `after`, the person deletes the two characters, so the line is empty.
fn clear_line_later(r: &Rig, after: Duration) {
    let env = r.env.clone();
    r.rt.spawn(async move {
        tokio::time::sleep(after).await;
        env.terminals
            .write_input(CONSOLE, vec![0x7f, 0x7f])
            .expect("input");
    });
}

fn wait_until(r: &Rig, what: &str, f: impl Fn() -> bool) {
    let ok = r.rt.block_on(async {
        for _ in 0..3000 {
            if f() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        false
    });
    assert!(ok, "never happened: {what}: {:?}", action_events(r));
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

#[test]
fn dirty_wait_the_command_runs_once_the_person_clears_the_line() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    set_wait(&r, 10_000);
    type_unfinished_line(&r);
    r.send("what kernel is this?").unwrap();
    clear_line_later(&r, Duration::from_millis(200));
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(
        result.1.contains("状态：succeeded，退出码：0"),
        "{}",
        result.1
    );
    assert!(sent(&console).contains("uname -a"));
    assert_eq!(
        action_events(&r),
        [
            "action.proposed",
            "action.decided",
            "action.approved",
            "action.started",
            "action.finished"
        ]
    );
}

#[test]
fn dirty_wait_a_line_that_stays_is_refused_after_the_wait_and_nothing_is_written() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    set_wait(&r, 300);
    type_unfinished_line(&r);
    r.send("what kernel is this?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(result.2, "{result:?}");
    assert!(
        result.1.contains("console_state") && result.1.contains("shell_dirty"),
        "{}",
        result.1
    );
    assert_eq!(sent(&console), "ab", "only what the person typed");
    let events = action_events(&r);
    assert!(!events.contains(&"action.started".to_owned()), "{events:?}");
    assert_eq!(events.last().map(String::as_str), Some("action.rejected"));
}

#[test]
fn dirty_wait_a_state_other_than_dirty_or_idle_ends_the_wait_with_that_state() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    set_wait(&r, 10_000);
    type_unfinished_line(&r);
    r.send("what kernel is this?").unwrap();
    let env = r.env.clone();
    r.rt.spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let session = env.terminals.get(CONSOLE).expect("session");
        // A pager comes up while the person's line is still there.
        session.note_output(b"\r\n--More--");
    });
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(result.2, "{result:?}");
    assert!(
        result.1.contains("console_state") && result.1.contains("pager"),
        "{}",
        result.1
    );
    assert_eq!(sent(&console), "ab");
}

#[test]
fn dirty_wait_a_stop_ends_the_wait_at_once_and_the_action_is_cancelled() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    set_wait(&r, 10_000);
    type_unfinished_line(&r);
    r.send("what kernel is this?").unwrap();
    wait_until(&r, "the action to be decided", || {
        action_events(&r).contains(&"action.decided".to_owned())
    });
    // Let the wait begin.
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(100)).await });

    let started = Instant::now();
    r.ai.stop_for(&r.key(), false);
    assert!(started.elapsed() < Duration::from_millis(200));
    assert_eq!(sent(&console), "ab", "nothing was written for the command");
    let events = audit(&r);
    let finished: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "action.finished")
        .collect();
    assert_eq!(finished.len(), 1, "{events:?}");
    assert_eq!(finished[0]["payload"]["status"], "cancelled");
    assert!(events.iter().all(|e| e["type"] != "action.started"));
}

#[test]
fn dirty_wait_an_ssh_exec_command_does_not_wait_for_a_dirty_serial_console() {
    let r = rig_with(
        vec![ssh_call("c1", "uname -a"), answer()],
        std::sync::Arc::new(RefuseAll),
    );
    private_endpoint(&r);
    let console = console();
    attach(&r, &console);
    let server = attach_ssh(&r);
    // The SSH tab: its command goes over exec, the serial line is not its own.
    r.bind(SSH_ID);
    set_wait(&r, 10_000);
    type_unfinished_line(&r);
    r.send("what kernel?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(
        result.1.contains("状态：succeeded，退出码：0"),
        "{}",
        result.1
    );
    assert_eq!(server.seen.lock().unwrap().exec_requests, ["uname -a"]);
    assert_eq!(sent(&console), "ab", "the serial console was not touched");
}

#[test]
fn dirty_wait_no_started_event_exists_before_the_bytes_are_written() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    set_wait(&r, 10_000);
    type_unfinished_line(&r);
    r.send("what kernel is this?").unwrap();
    wait_until(&r, "the action to be decided", || {
        action_events(&r).contains(&"action.decided".to_owned())
    });
    // Still waiting: neither approved nor started is on record, nothing was sent.
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(150)).await });
    let events = action_events(&r);
    assert_eq!(events, ["action.proposed", "action.decided"]);
    assert_eq!(sent(&console), "ab");

    clear_line_later(&r, Duration::from_millis(10));
    assert!(r.until(|e| completed_turns(e) == 1));
    assert!(sent(&console).contains("uname -a"));
    let events = action_events(&r);
    let started = events.iter().position(|e| e == "action.started");
    let approved = events.iter().position(|e| e == "action.approved");
    assert!(approved.is_some() && approved < started, "{events:?}");
}
