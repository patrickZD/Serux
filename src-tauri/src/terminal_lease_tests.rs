//! The write lease of a terminal session (T133, AC-166, AC-08): keys are refused
//! while the AI holds the connection, and a takeover ends the running command
//! within `<TAKEOVER_LATENCY_MS>` without anyone's answer.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serux_console::testkit::FakeConsole;
use serux_console::{
    run_serial, ConsoleState, Denied, Holder, Profile, SerialRun, TAKEOVER_LATENCY_MS,
};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::ByteLink;
use serux_types::permission::Mode;
use serux_types::status::ActionStatus;

use super::*;

/// A session on a fake console that is at its prompt and has seen it.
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

fn approved(command: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".into(),
        connection: "com:thor".into(),
        command: command.into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([4; 16]))
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn lease_the_keys_of_the_person_are_refused_while_the_ai_holds_the_connection() {
    let console = FakeConsole::new();
    let (sessions, _) = session_on(&console);
    sessions
        .acquire_ai("com:thor", "act-1", "uname -a")
        .expect("lease");

    let outcome = sessions
        .write_input("com:thor", b"ls".to_vec())
        .expect("input");

    assert_eq!(
        outcome,
        InputOutcome::Rejected(Holder::AiAction("act-1".into()))
    );
    assert!(console.written().is_empty(), "nothing reached the device");
    assert!(sessions.release_ai("com:thor", "act-1"));
    assert_eq!(
        sessions
            .write_input("com:thor", b"ls".to_vec())
            .expect("input"),
        InputOutcome::Sent
    );
    assert_eq!(console.written(), b"ls");
}

#[test]
fn lease_the_ai_is_refused_for_a_console_that_is_not_idle_and_for_a_typing_person() {
    let console = FakeConsole::new();
    let (sessions, session) = session_on(&console);
    sessions
        .write_input("com:thor", b"l".to_vec())
        .expect("input");
    assert_eq!(session.console_state(), ConsoleState::ShellDirty);
    let denied = sessions
        .acquire_ai("com:thor", "a1", "ls")
        .expect_err("refused");
    assert!(
        matches!(denied, LeaseError::Denied(Denied::NotIdle(_))),
        "{denied:?}"
    );

    sessions
        .write_input("com:thor", b"\x03".to_vec())
        .expect("input");
    session.note_output(b"^C\r\nroot@thor:~# ");
    let denied = sessions
        .acquire_ai("com:thor", "a1", "ls")
        .expect_err("typing");
    assert!(
        matches!(denied, LeaseError::Denied(Denied::UserTyping { .. })),
        "{denied:?}"
    );
}

#[test]
fn lease_an_unknown_connection_has_no_lease() {
    let sessions = Sessions::default();
    assert!(matches!(
        sessions.acquire_ai("com:none", "a1", "ls"),
        Err(LeaseError::NoSession)
    ));
    assert!(sessions.lease_view("com:none").is_none());
}

#[test]
fn lease_the_view_names_the_holder_and_the_command_for_the_banner() {
    let console = FakeConsole::new();
    let (sessions, _) = session_on(&console);
    let before = sessions.lease_view("com:thor").expect("view");
    assert_eq!(before.holder, "user");

    sessions
        .acquire_ai("com:thor", "act-1", "uname -a")
        .expect("lease");
    let view = sessions.lease_view("com:thor").expect("view");
    assert_eq!(view.holder, "ai_action");
    assert_eq!(view.action_id.as_deref(), Some("act-1"));
    assert_eq!(view.command.as_deref(), Some("uname -a"));
    assert!(view.elapsed_ms.is_some());
}

#[test]
fn lease_a_takeover_returns_it_and_can_send_the_interrupt_when_asked() {
    for (send_interrupt, expected) in [(false, &b""[..]), (true, &b"\x03"[..])] {
        let console = FakeConsole::new();
        let (sessions, _) = session_on(&console);
        sessions
            .acquire_ai("com:thor", "a1", "sleep 9")
            .expect("lease");

        let took = sessions
            .takeover("com:thor", send_interrupt)
            .expect("takeover");

        assert!(took, "the AI held it");
        assert_eq!(
            sessions.lease_view("com:thor").expect("view").holder,
            "user"
        );
        assert_eq!(
            console.written(),
            expected,
            "send_interrupt {send_interrupt}"
        );
    }
}

#[test]
fn lease_a_takeover_when_the_person_already_holds_it_does_nothing() {
    let console = FakeConsole::new();
    let (sessions, _) = session_on(&console);
    assert!(!sessions.takeover("com:thor", true).expect("takeover"));
    assert!(console.written().is_empty(), "no interrupt for nothing");
}

#[test]
fn takeover_latency_a_running_command_ends_within_the_limit_with_no_model_involved() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let console = FakeConsole::new().with_hang("sleep 600", false);
        let (sessions, session) = session_on(&console);
        let flag = sessions
            .acquire_ai("com:thor", "act-1", "sleep 600")
            .expect("lease");
        let profile = Profile::linux_posix().expect("profile");
        let options = SerialRun {
            profile: &profile,
            nonce: "a1b2c3d4",
            timeout: Duration::from_secs(30),
            grace: Duration::from_secs(2),
            takeover: Some(flag),
            channel: serux_console::Channel::Serial,
            sudo: None,
        };
        let log = NullLog;
        let ended_at = Arc::new(Mutex::new(None::<Instant>));
        let link = session.link.clone();
        let running = {
            let ended_at = ended_at.clone();
            let run = run_serial(
                approved("sleep 600"),
                "sleep 600",
                ConsoleState::ShellIdle,
                &*link,
                &log,
                options,
            );
            async move {
                let report = run.await.expect("run");
                *ended_at.lock().unwrap() = Some(Instant::now());
                report
            }
        };
        let taking = async {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let at = Instant::now();
            assert!(sessions.takeover("com:thor", false).expect("takeover"));
            at
        };

        let (report, took_over_at) = tokio::join!(running, taking);

        let ended = ended_at.lock().unwrap().expect("ended");
        let latency = ended.saturating_duration_since(took_over_at);
        assert!(
            latency <= Duration::from_millis(TAKEOVER_LATENCY_MS),
            "the run ended {latency:?} after the takeover"
        );
        assert_eq!(report.status, ActionStatus::Unknown);
        assert_eq!(report.reason.as_deref(), Some("taken_over"));
        assert_eq!(
            sessions.lease_view("com:thor").expect("view").holder,
            "user"
        );
    });
}

/// An audit log that takes everything.
struct NullLog;

impl serux_console::ActionLog for NullLog {
    fn append(
        &self,
        _event: serux_console::ActionEvent,
    ) -> Result<(), serux_console::AuditFailure> {
        Ok(())
    }
}
