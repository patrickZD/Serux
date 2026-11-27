//! "Don't ask again" (T139, AC-167).

use std::sync::Mutex;

use serux_console::{ActionEvent, ActionLog, AuditFailure};
use serux_types::event::EventType;
use serux_types::permission::{RuleDecision, RuleLayer};

use super::{make_rule, remember, NotMade};
use crate::ai_approve::Remember;

#[derive(Default)]
struct Log {
    events: Mutex<Vec<ActionEvent>>,
    fail: bool,
}

impl ActionLog for Log {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        if self.fail {
            return Err(AuditFailure);
        }
        self.events.lock().unwrap().push(event);
        Ok(())
    }
}

#[test]
fn a_device_rule_allows_the_kind_of_command_on_linux_shells() {
    let (rule, layer) = make_rule(Remember::Device, "mkdir /tmp/x").expect("rule");
    assert_eq!(layer, RuleLayer::Device);
    assert_eq!(rule.decision, RuleDecision::Allow);
    assert_eq!(rule.pattern, "mkdir *");
    assert_eq!(rule.console.as_deref(), Some("linux_shell"));
    assert!(rule.check().is_ok());
}

#[test]
fn the_same_command_gives_the_same_rule_id_so_a_second_ask_replaces() {
    let a = make_rule(Remember::Session, "mkdir /tmp/a").unwrap().0;
    let b = make_rule(Remember::Session, "mkdir /tmp/b").unwrap().0;
    assert_eq!(a.id, b.id);
    let device = make_rule(Remember::Device, "mkdir /tmp/a").unwrap().0;
    assert_ne!(a.id, device.id);
}

#[test]
fn no_rule_for_r2_or_a_compound_line() {
    assert!(make_rule(Remember::Device, "reboot").is_none());
    assert!(make_rule(Remember::Device, "ls; frobnicate").is_none());
}

#[test]
fn the_audit_event_is_written_before_the_rule_is_kept() {
    let log = Log::default();
    let kept = Mutex::new(Vec::new());
    remember(
        Remember::Device,
        "mkdir /tmp/x",
        &log,
        "act-1",
        "ssh:lab",
        |rule, layer| {
            // The event is already there when the rule is handed over.
            assert_eq!(log.events.lock().unwrap().len(), 1);
            kept.lock().unwrap().push((rule.pattern, layer));
            Ok(())
        },
    )
    .expect("made");
    let events = log.events.lock().unwrap();
    assert_eq!(events[0].event_type, EventType::RuleChanged);
    assert_eq!(events[0].payload["op"], "add");
    assert_eq!(events[0].payload["match"], "mkdir *");
    assert_eq!(kept.lock().unwrap().len(), 1);
}

#[test]
fn a_failed_audit_write_makes_no_rule() {
    let log = Log {
        fail: true,
        ..Log::default()
    };
    let mut called = false;
    let got = remember(
        Remember::Device,
        "mkdir /tmp/x",
        &log,
        "act-1",
        "ssh:lab",
        |_, _| {
            called = true;
            Ok(())
        },
    );
    assert_eq!(got, Err(NotMade::AuditFailed));
    assert!(!called);
}
