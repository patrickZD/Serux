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

    let stop = l.stop(None);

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
    let _ = l.stop(None);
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
    assert_eq!(l.stop(None).closed.len(), 1);
    assert!(l.stop(None).closed.is_empty());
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
    let stop = l.stop(None);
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
    l.begin_turn(None);
    assert!(l.stop(None).list.is_empty());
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
    let stop = l.stop(None);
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

fn in_conv(
    conv: Option<&str>,
    id: &str,
    t: EventType,
    extra: serde_json::Value,
) -> serde_json::Value {
    let mut p = json!({"action_id": id, "connection": "c1", "command": id});
    if let Some(c) = conv {
        p["conversation_id"] = json!(c);
    }
    p.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let _ = t;
    p
}

fn seen(l: &ActionLedger, conv: Option<&str>, id: &str, t: EventType) {
    l.observe_entry("thor", t, &in_conv(conv, id, t, json!({})));
}

#[test]
fn begin_turn_clears_only_that_conversations_actions() {
    let l = ActionLedger::default();
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    seen(&l, Some("B"), "b1", EventType::ActionProposed);
    l.begin_turn(Some("A"));
    assert!(l.stop(Some("A")).list.is_empty());
    assert_eq!(l.stop(Some("B")).cancelled, ["b1"]);
}

#[test]
fn stop_closes_only_that_conversations_actions() {
    let l = ActionLedger::default();
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    seen(&l, Some("B"), "b1", EventType::ActionProposed);
    seen(&l, Some("B"), "b1", EventType::ActionStarted);
    let stop = l.stop(Some("A"));
    assert_eq!(stop.cancelled, ["a1"]);
    assert!(stop.unknown.is_empty());
    assert_eq!(stop.closed.len(), 1);
    // B is untouched: its late end is still kept, then it counts as executed.
    let end = in_conv(
        Some("B"),
        "b1",
        EventType::ActionFinished,
        json!({"status": "succeeded"}),
    );
    assert_eq!(
        l.observe_entry("thor", EventType::ActionFinished, &end),
        Observed::Keep
    );
    assert_eq!(l.stop(Some("B")).executed, ["b1"]);
}

#[test]
fn an_event_without_conversation_id_counts_as_the_unnamed_conversation() {
    let l = ActionLedger::default();
    seen(&l, None, "n1", EventType::ActionProposed);
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    let stop = l.stop(None);
    assert_eq!(stop.cancelled, ["n1"]);
    assert_eq!(l.stop(Some("A")).cancelled, ["a1"]);
}

// ADR-0062 B17: `read_action_output` asks whose action an id is. A new turn
// starts a new list; who proposed an earlier action is not forgotten.
#[test]
fn an_action_stays_its_conversations_after_the_next_turn_begins() {
    let l = ActionLedger::default();
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    seen(&l, Some("B"), "b1", EventType::ActionProposed);
    seen(&l, None, "n1", EventType::ActionProposed);
    l.begin_turn(Some("A"));
    assert!(l.proposed_by("a1", "A"));
    assert!(!l.proposed_by("b1", "A"), "another conversation's");
    assert!(!l.proposed_by("n1", "A"), "the unnamed conversation's");
    assert!(!l.proposed_by("act-nope", "A"), "no such action");
    // A later event that names another conversation changes nothing.
    seen(&l, Some("B"), "a1", EventType::ActionProposed);
    assert!(l.proposed_by("a1", "A") && !l.proposed_by("a1", "B"));
}

// The owners live as long as the app; a device session that ends takes the
// owners of its actions with it, so the map does not grow for good. Its
// action ids cannot be read back from a closed session anyway.
#[test]
fn owners_of_a_closed_device_session_are_forgotten() {
    let l = ActionLedger::default();
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    let other = in_conv(Some("B"), "b1", EventType::ActionProposed, json!({}));
    l.observe_entry("thor-b", EventType::ActionProposed, &other);

    l.session_ended("thor");

    assert!(!l.proposed_by("a1", "A"), "the ended session's");
    assert!(l.proposed_by("b1", "B"), "another device's stay");
}

#[test]
fn stop_connection_closes_only_that_connections_actions_of_the_conversation() {
    let l = ActionLedger::default();
    // `in_conv` puts every action on connection `c1`; one more goes to `c2`.
    seen(&l, Some("A"), "a1", EventType::ActionProposed);
    seen(&l, Some("A"), "a1", EventType::ActionStarted);
    let mut other = in_conv(Some("A"), "a2", EventType::ActionProposed, json!({}));
    other["connection"] = json!("c2");
    l.observe_entry("thor", EventType::ActionProposed, &other);

    let stop = l.stop_connection(Some("A"), "c1");

    assert_eq!(stop.running_connections, ["c1"]);
    assert_eq!(stop.unknown, ["a1"]);
    // The action on the other connection is still open.
    assert_eq!(l.stop(Some("A")).cancelled, ["a2"]);
}
