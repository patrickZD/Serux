//! What Stop writes (T142, DESIGN.md 4.7.5, 4.13.3, AC-169).

use std::cell::RefCell;

use serde_json::json;
use serux_console::ActionEvent;
use serux_types::event::{Actor, EventType};

use super::finish;
use crate::action_ledger::ActionLedger;
use crate::audit_queue::AuditEntry;

fn ev(id: &str, conn: &str, t: EventType, payload: serde_json::Value) -> ActionEvent {
    ActionEvent {
        action_id: id.to_owned(),
        connection: conn.to_owned(),
        event_type: t,
        actor: Actor::System,
        payload,
    }
}

fn started(l: &ActionLedger, device: &str, id: &str, conn: &str) {
    l.observe(
        device,
        &ev(id, conn, EventType::ActionProposed, json!({"command": id})),
    );
    l.observe(device, &ev(id, conn, EventType::ActionStarted, json!({})));
}

fn written(l: &ActionLedger, interrupt: bool) -> Vec<(String, AuditEntry)> {
    let out = RefCell::new(Vec::new());
    finish(&l.stop(), interrupt, &|device, entry| {
        out.borrow_mut().push((device.to_owned(), entry));
    });
    out.into_inner()
}

#[test]
fn a_closed_action_gets_its_finished_event_with_the_status_stop_gave_it() {
    let l = ActionLedger::default();
    started(&l, "thor", "run", "c1");
    l.observe(
        "thor",
        &ev(
            "wait",
            "c1",
            EventType::ActionProposed,
            json!({"command": "reboot"}),
        ),
    );

    let events = written(&l, false);
    let finished: Vec<(&str, &str)> = events
        .iter()
        .filter(|(_, e)| e.event_type == EventType::ActionFinished)
        .map(|(_, e)| {
            (
                e.payload["action_id"].as_str().unwrap(),
                e.payload["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(finished, [("run", "unknown"), ("wait", "cancelled")]);
    let first = &events[0].1;
    assert_eq!(first.payload["reason"], "stopped");
    assert_eq!(first.payload["connection"], "c1");
}

#[test]
fn the_stop_event_lists_the_actions_of_its_own_device_and_says_whether_it_interrupted() {
    let l = ActionLedger::default();
    started(&l, "thor", "t1", "c1");
    started(&l, "orin", "o1", "c2");

    let events = written(&l, true);
    let stops: Vec<&(String, AuditEntry)> = events
        .iter()
        .filter(|(_, e)| e.event_type == EventType::Stop)
        .collect();
    assert_eq!(stops.len(), 2);
    let thor = stops.iter().find(|(d, _)| d == "thor").unwrap();
    assert_eq!(thor.1.actor, Actor::User);
    assert_eq!(thor.1.payload["interrupt"], true);
    assert_eq!(thor.1.payload["unknown"], json!(["t1"]));
    assert_eq!(thor.1.payload["cancelled"], json!([]));
    assert_eq!(thor.1.payload["executed"], json!([]));
}

#[test]
fn a_stop_with_no_actions_writes_nothing() {
    let l = ActionLedger::default();
    assert!(written(&l, false).is_empty());
}
