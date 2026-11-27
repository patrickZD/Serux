//! `send_keys` on a terminal (T138, DESIGN.md 4.6.3, 4.7.4, RL-01, RL-10): the keys
//! reach the device only after the audit is written, under the same write lease
//! as a command, and the lease is let go however the call ends.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_console::{ActionEvent, ActionLog, AuditFailure, Denied, ExecError, Holder};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::ByteLink;
use serux_types::event::EventType;
use serux_types::permission::Mode;
use serux_types::risk::Risk;
use serux_types::status::ActionStatus;

use super::exec::{KeysError, KeysRun};
use super::*;

fn approved(text: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-k".into(),
        connection: "com:thor".into(),
        command: text.into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit_fixed(
            action,
            Risk::R1,
            Source::Ai,
            &ctx,
            Nonce::from_random([5; 16]),
        )
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        other => panic!("auto mode lets R1 through, got {other:?}"),
    }
}

/// Collects the events; refuses them all when told to.
#[derive(Default)]
struct Log {
    events: Mutex<Vec<ActionEvent>>,
    refuse: bool,
}

impl ActionLog for Log {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        if self.refuse {
            return Err(AuditFailure);
        }
        self.events.lock().unwrap().push(event);
        Ok(())
    }
}

impl Log {
    fn types(&self) -> Vec<EventType> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.event_type)
            .collect()
    }
}

fn session_on(console: &Arc<FakeConsole>) -> (Sessions, Arc<Session>) {
    let sessions = Sessions::default();
    let link: Arc<dyn ByteLink> = console.clone();
    sessions
        .attach("com:thor", link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    session.note_output(b"root@thor:~# ");
    (sessions, session)
}

fn run<'a>(log: &'a Log, bytes: &[u8], settle: Duration) -> KeysRun<'a> {
    KeysRun {
        id: "com:thor",
        approved: approved("ctrl_c"),
        bytes: bytes.to_vec(),
        sent_text: "ctrl_c".into(),
        channel: serux_console::Channel::Serial,
        settle,
        log,
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

fn holder(sessions: &Sessions) -> &'static str {
    sessions.lease_view("com:thor").expect("view").holder
}

#[test]
fn keys_reach_the_device_after_the_audit_and_the_lease_is_let_go() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        let log = Log::default();

        let report = sessions
            .type_ai(run(&log, b"\x03", Duration::from_millis(30)))
            .await
            .expect("typed");

        assert_eq!(console.written(), b"\x03");
        assert_eq!(report.action_id, "act-k");
        // Bytes went out and nothing says what they did: not a success (RL-09).
        assert_eq!(report.status, ActionStatus::Unknown);
        assert_eq!(
            log.types(),
            [
                EventType::ActionApproved,
                EventType::ActionStarted,
                EventType::ActionFinished
            ]
        );
        let started = log.events.lock().unwrap()[1].payload.clone();
        assert_eq!(started["sent"], "ctrl_c");
        assert_eq!(started["sent_len"], 1);
        assert_eq!(holder(&sessions), "user", "the lease is given back");
    });
}

#[test]
fn keys_are_not_sent_when_the_audit_cannot_be_written() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        let log = Log {
            refuse: true,
            ..Log::default()
        };

        let err = sessions
            .type_ai(run(&log, b"\x03", Duration::from_millis(30)))
            .await
            .expect_err("refused");

        assert!(matches!(err, KeysError::Exec(ExecError::Audit)), "{err:?}");
        assert!(
            console.written().is_empty(),
            "nothing reached the device (RL-10)"
        );
        assert_eq!(holder(&sessions), "user");
    });
}

#[test]
fn keys_wait_for_nobody_else_to_hold_the_connection() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        sessions
            .acquire_ai("com:thor", "act-1", "uname -a")
            .expect("a command holds it");
        let log = Log::default();

        let err = sessions
            .type_ai(run(&log, b"\x03", Duration::from_millis(30)))
            .await
            .expect_err("held");

        assert!(
            matches!(err, KeysError::Denied(Denied::Held(Holder::AiAction(_)))),
            "{err:?}"
        );
        assert!(console.written().is_empty());
        assert!(log.types().is_empty(), "nothing was recorded");
    });
}

#[test]
fn keys_work_where_a_command_would_not_be_taken() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, session) = session_on(&console);
        // The person began a line: a command waits, a key to leave it does not.
        sessions
            .write_input("com:thor", b"l".to_vec())
            .expect("input");
        assert_eq!(
            session.console_state(),
            serux_console::ConsoleState::ShellDirty
        );
        tokio::time::sleep(Duration::from_millis(serux_console::USER_IDLE_MS + 50)).await;
        let log = Log::default();

        sessions
            .type_ai(run(&log, b"\x03", Duration::from_millis(30)))
            .await
            .expect("typed");

        assert!(console.written().ends_with(b"\x03"));
    });
}

#[test]
fn keys_dropped_by_a_stop_let_the_lease_go() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        let log = Log::default();

        // A long settle time stands for a call that is still waiting; stop drops it.
        let waited = tokio::time::timeout(
            Duration::from_millis(100),
            sessions.type_ai(run(&log, b"\x03", Duration::from_secs(60))),
        )
        .await;

        assert!(waited.is_err(), "still waiting");
        assert_eq!(holder(&sessions), "user", "the lease is given back (RL-05)");
    });
}

#[test]
fn keys_stop_waiting_when_the_person_takes_over() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        let log = Log::default();

        let typing = sessions.type_ai(run(&log, b"\x03", Duration::from_secs(60)));
        let takeover = async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            sessions.takeover("com:thor", false).expect("takeover");
        };
        let (report, ()) = tokio::join!(typing, takeover);

        let report = report.expect("the keys were sent before the takeover");
        assert!(report.taken_over);
        assert_eq!(holder(&sessions), "user");
    });
}
