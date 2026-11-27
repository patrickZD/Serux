//! The ledger of this turn's actions (T142, DESIGN.md 4.7.5, 4.13.3, AC-169).

use serde_json::json;
use serux_console::ActionEvent;
use serux_types::event::{Actor, EventType};

use super::{ActionLedger, Observed};

fn ev(id: &str, event_type: EventType, payload: serde_json::Value) -> ActionEvent {
    ActionEvent {
        action_id: id.to_owned(),
        connection: "c1".to_owned(),
        event_type,
        actor: Actor::System,
        payload,
    }
}

fn proposed(l: &ActionLedger, id: &str, command: &str) {
    l.observe(
        "thor",
        &ev(
            id,
            EventType::ActionProposed,
            json!({"kind": "run_command", "command": command}),
        ),
    );
}

fn step(l: &ActionLedger, id: &str, t: EventType) {
    assert_eq!(l.observe("thor", &ev(id, t, json!({}))), Observed::Keep);
}

fn finished(l: &ActionLedger, id: &str, status: &str) {
    let e = ev(id, EventType::ActionFinished, json!({"status": status}));
    assert_eq!(l.observe("thor", &e), Observed::Keep);
}

#[test]
fn a_stop_cancels_what_was_not_sent_and_marks_what_was_sent_unknown() {
    let l = ActionLedger::default();
    proposed(&l, "a", "uname");
    step(&l, "a", EventType::ActionApproved);
    step(&l, "a", EventType::ActionStarted);
    finished(&l, "a", "succeeded");
    proposed(&l, "b", "reboot");
    step(&l, "b", EventType::ActionDecided);
    proposed(&l, "c", "sleep 100");
    step(&l, "c", EventType::ActionApproved);
    step(&l, "c", EventType::ActionStarted);

    let stop = l.stop();

    assert_eq!(stop.executed, ["a"]);
    assert_eq!(stop.cancelled, ["b"]);
    assert_eq!(stop.unknown, ["c"]);
    let closed: Vec<(&str, &str)> = stop
        .closed
        .iter()
        .map(|c| (c.action_id.as_str(), c.status))
        .collect();
    assert_eq!(closed, [("b", "cancelled"), ("c", "unknown")]);
    assert!(stop
        .closed
        .iter()
        .all(|c| c.device == "thor" && c.connection == "c1"));
    assert_eq!(stop.running_connections, ["c1"]);
}

#[test]
fn what_the_executor_writes_after_the_stop_closed_an_action_is_dropped() {
    let l = ActionLedger::default();
    proposed(&l, "c", "sleep 100");
    step(&l, "c", EventType::ActionApproved);
    step(&l, "c", EventType::ActionStarted);
    let _ = l.stop();
    let late = ev(
        "c",
        EventType::ActionFinished,
        json!({"status": "succeeded"}),
    );
    assert_eq!(l.observe("thor", &late), Observed::Skip);
}

#[test]
fn a_second_stop_closes_nothing_again() {
    let l = ActionLedger::default();
    proposed(&l, "b", "reboot");
    assert_eq!(l.stop().closed.len(), 1);
    assert!(l.stop().closed.is_empty());
}

#[test]
fn the_panel_list_has_what_ran_what_did_not_and_what_is_unknown() {
    let l = ActionLedger::default();
    proposed(&l, "a", "uname");
    step(&l, "a", EventType::ActionStarted);
    finished(&l, "a", "failed");
    proposed(&l, "d", "rm x");
    l.observe(
        "thor",
        &ev(
            "d",
            EventType::ActionRejected,
            json!({"by": "user", "reason": null}),
        ),
    );
    proposed(&l, "e", "sleep 9");
    step(&l, "e", EventType::ActionStarted);
    let stop = l.stop();
    let list = &stop.list;
    let pick = |g: &str| -> Vec<&str> {
        list.iter()
            .filter(|i| i.group == g)
            .map(|i| i.command.as_str())
            .collect()
    };
    assert_eq!(pick("executed"), ["uname"]);
    assert_eq!(pick("not_executed"), ["rm x"]);
    assert_eq!(pick("unknown"), ["sleep 9"]);
}

#[test]
fn a_new_turn_starts_with_an_empty_ledger() {
    let l = ActionLedger::default();
    proposed(&l, "a", "uname");
    l.begin_turn();
    assert!(l.stop().list.is_empty());
}

#[test]
fn events_that_are_not_actions_pass_through() {
    let l = ActionLedger::default();
    let e = ev("x", EventType::CredentialFilled, json!({}));
    assert_eq!(l.observe("thor", &e), Observed::Keep);
}

#[test]
fn an_entry_of_the_audit_sink_carries_its_ids_in_the_payload() {
    let l = ActionLedger::default();
    let payload = |extra: serde_json::Value| {
        let mut p = json!({"action_id": "z", "connection": "c9"});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        p
    };
    l.observe_entry(
        "thor",
        EventType::ActionProposed,
        &payload(json!({"command": "uptime"})),
    );
    l.observe_entry("thor", EventType::ActionStarted, &payload(json!({})));
    let stop = l.stop();
    assert_eq!(stop.unknown, ["z"]);
    assert_eq!(stop.running_connections, ["c9"]);
    assert_eq!(
        l.observe_entry(
            "thor",
            EventType::ActionFinished,
            &payload(json!({"status": "succeeded"}))
        ),
        Observed::Skip
    );
    assert_eq!(
        l.observe_entry("thor", EventType::ActionFinished, &json!({"status": "x"})),
        Observed::Keep
    );
}
