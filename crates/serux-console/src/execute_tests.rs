//! Tests of the single execution entry (T126, AC-162, RL-10): the audit records
//! are on disk before a byte reaches the link.

use std::sync::Mutex;

use serux_policy::{
    AiAction, ApprovalBook, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::mem_link::ConsoleMode;
use serux_transport::MemLink;
use serux_types::event::{Actor, EventType};
use serux_types::permission::Mode;
use serux_types::status::ActionStatus;

use crate::{execute, ActionEvent, ActionLog, AuditFailure, Channel, ExecError, Finish, SendPlan};

/// Keeps events in order; can be told to fail the nth append (1-based).
struct FakeLog {
    events: Mutex<Vec<ActionEvent>>,
    fail_at: Option<usize>,
}

impl FakeLog {
    fn new(fail_at: Option<usize>) -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            fail_at,
        }
    }

    fn types(&self) -> Vec<EventType> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.event_type)
            .collect()
    }
}

impl ActionLog for FakeLog {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        let mut events = self.events.lock().unwrap();
        if self.fail_at == Some(events.len() + 1) {
            return Err(AuditFailure);
        }
        events.push(event);
        Ok(())
    }
}

fn approved(command: &str, mode: Mode) -> serux_policy::Approved<AiAction> {
    let ctx = Context {
        mode,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".to_owned(),
        connection: "com:thor".to_owned(),
        command: command.to_owned(),
    };
    match ApprovalBook::default()
        .submit(action, Source::Ai, &ctx, Nonce::from_random([7; 16]))
        .expect("submit")
        .1
    {
        Outcome::Approved(a) => a,
        other => panic!("{command}: wanted approved, got {other:?}"),
    }
}

fn plan(wire: &str) -> SendPlan {
    SendPlan {
        channel: Channel::Serial,
        wire: wire.as_bytes().to_vec(),
        sent_text: wire.to_owned(),
        write_owner: "ai".to_owned(),
    }
}

fn run(log: &FakeLog, link: &MemLink) -> Result<crate::Started, ExecError> {
    execute(
        approved("uname -a", Mode::Auto),
        plan("uname -a\n"),
        link,
        log,
    )
}

#[test]
fn audit_first_records_approved_then_started_then_sends() {
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(None);
    run(&log, &link).expect("execute");
    assert_eq!(
        log.types(),
        vec![EventType::ActionApproved, EventType::ActionStarted]
    );
    assert_eq!(link.written(), b"uname -a\n");
}

#[test]
fn audit_first_failed_approved_write_sends_nothing() {
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(Some(1));
    assert!(matches!(run(&log, &link), Err(ExecError::Audit)));
    assert!(link.written().is_empty());
}

#[test]
fn audit_first_failed_started_write_sends_nothing() {
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(Some(2));
    assert!(matches!(run(&log, &link), Err(ExecError::Audit)));
    assert!(link.written().is_empty());
}

#[test]
fn audit_first_link_error_is_reported_after_started() {
    let link = MemLink::new(ConsoleMode::Silent);
    link.disconnect();
    let log = FakeLog::new(None);
    assert!(matches!(run(&log, &link), Err(ExecError::Link(_))));
    assert_eq!(log.types().len(), 2);
}

#[test]
fn audit_first_finish_appends_the_last_event_with_its_fields() {
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(None);
    let started = run(&log, &link).expect("run");
    let finish = Finish {
        status: ActionStatus::Succeeded,
        exit_code: Some(0),
        duration_ms: 12,
        output_bytes: 5,
        truncated_bytes: 0,
        async_kernel_lines: 0,
        reason: None,
    };
    started.finish(&log, finish).expect("finish");
    assert_eq!(
        log.types(),
        vec![
            EventType::ActionApproved,
            EventType::ActionStarted,
            EventType::ActionFinished
        ]
    );
    let events = log.events.lock().unwrap();
    assert!(events.iter().all(|e| e.action_id == "act-1"));
    assert_eq!(events[0].actor, Actor::System);
    assert_eq!(events[0].payload["by"], "policy");
    assert_eq!(events[0].payload["final_risk"], "R0");
    assert_eq!(events[1].payload["sent"], "uname -a\n");
    assert_eq!(events[1].payload["sent_len"], 9);
    assert_eq!(events[1].payload["write_owner"], "ai");
    assert_eq!(events[2].payload["exit_code"], 0);
    assert_eq!(events[2].payload["status"], "succeeded");
}

#[test]
fn audit_first_started_records_the_text_not_the_wire_bytes() {
    // `sent_text` is already redacted by the caller; the raw wire bytes are never logged.
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(None);
    let mut p = plan("echo hi\n");
    p.sent_text = "echo <redacted>\n".to_owned();
    execute(approved("echo hi", Mode::Auto), p, &*link, &log).expect("run");
    let events = log.events.lock().unwrap();
    assert_eq!(events[1].payload["sent"], "echo <redacted>\n");
    assert!(!events[1].payload.to_string().contains("echo hi"));
}

#[test]
fn a_clicked_suggestion_is_approved_by_the_user_who_names_who_suggested_it() {
    let ctx = Context {
        mode: Mode::Observe,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-2".to_owned(),
        connection: "com:thor".to_owned(),
        command: "uname -a".to_owned(),
    };
    let approved = match ApprovalBook::default()
        .submit(
            action,
            Source::UserClickedSuggestion,
            &ctx,
            Nonce::from_random([8; 16]),
        )
        .expect("submit")
        .1
    {
        Outcome::Approved(a) => a,
        other => panic!("wanted approved, got {other:?}"),
    };
    let link = MemLink::new(ConsoleMode::Silent);
    let log = FakeLog::new(None);
    execute(approved, plan("uname -a\n"), &*link, &log).expect("execute");
    let events = log.events.lock().unwrap();
    assert_eq!(events[0].event_type, EventType::ActionApproved);
    assert_eq!(events[0].actor, Actor::User);
    assert_eq!(events[0].payload["by"], "user");
    assert_eq!(events[0].payload["suggested_by"], "ai");
    assert_eq!(events[0].payload["confirmed_ack"], false);
    drop(events);
    // An action the model asked for carries no such field.
    let log = FakeLog::new(None);
    run(&log, &link).expect("run");
    assert!(log.events.lock().unwrap()[0]
        .payload
        .get("suggested_by")
        .is_none());
}
