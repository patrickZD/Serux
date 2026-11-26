//! Tests of `wait_for` and `login` on the fake console (T134, AC-168, ADR-0051).
//! The password goes to the device and nowhere else: not into the audit, not into
//! the report (RL-03).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serux_types::event::EventType;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;

use crate::login::{LoginAnswer, LoginSecrets};
use crate::test_support::{approved, FakeLog};
use crate::testkit::FakeConsole;
use crate::{
    run_login, wait_for, ActionEvent, ActionLog, AuditFailure, ConsoleState, LoginError, LoginRun,
    Profile, WaitEnd, WaitFor, WaitRequest,
};

const PASSWORD: &str = "CANARY-login-pw-7e31";

fn profile() -> &'static Profile {
    Box::leak(Box::new(Profile::linux_posix().expect("profile")))
}

// ---- wait_for ---------------------------------------------------------------

fn request(what: WaitFor, screen: &str, timeout_ms: u64) -> WaitRequest<'_> {
    WaitRequest {
        what,
        timeout: Duration::from_millis(timeout_ms),
        screen_tail: screen,
        takeover: None,
    }
}

fn pattern(text: &str) -> WaitFor {
    WaitFor::Pattern(text.to_owned())
}

#[tokio::test]
async fn wait_for_a_pattern_that_is_already_on_the_screen_matches_at_once() {
    let console = FakeConsole::new();
    let began = Instant::now();
    let got = wait_for(
        &*console,
        request(pattern("login: $"), "booting\nthor login: ", 2000),
    )
    .await
    .expect("wait");
    assert!(got.matched);
    assert_eq!(got.ended, WaitEnd::Matched);
    assert!(began.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn wait_for_a_pattern_that_arrives_later_is_found() {
    let console = FakeConsole::new();
    let say = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            console.say("kernel up\r\nthor login: ");
        })
    };
    let got = wait_for(&*console, request(pattern("login: $"), "", 3000))
        .await
        .expect("wait");
    say.await.expect("task");
    assert!(got.matched);
    assert!(got.output_tail.contains("kernel up"));
    assert!(got.waited >= Duration::from_millis(80));
}

#[tokio::test]
async fn wait_for_a_pattern_split_across_chunks_is_found() {
    let console = FakeConsole::new();
    let say = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            console.say("thor log");
            tokio::time::sleep(Duration::from_millis(50)).await;
            console.say("in: ");
        })
    };
    let got = wait_for(&*console, request(pattern("login: $"), "", 3000))
        .await
        .expect("wait");
    say.await.expect("task");
    assert!(got.matched);
}

#[tokio::test]
async fn wait_for_a_timeout_says_so_and_returns_the_recent_screen() {
    let console = FakeConsole::new();
    let got = wait_for(
        &*console,
        request(pattern("never appears"), "last words on screen", 150),
    )
    .await
    .expect("wait");
    assert!(!got.matched);
    assert_eq!(got.ended, WaitEnd::TimedOut);
    assert!(got.output_tail.contains("last words on screen"));
    assert!(got.waited >= Duration::from_millis(140));
}

#[tokio::test]
async fn wait_for_quiet_ends_when_the_console_has_said_nothing_for_that_long() {
    let console = FakeConsole::new();
    let say = {
        let console = console.clone();
        tokio::spawn(async move {
            for _ in 0..3 {
                tokio::time::sleep(Duration::from_millis(60)).await;
                console.say("tick\r\n");
            }
        })
    };
    let got = wait_for(
        &*console,
        request(WaitFor::Quiet(Duration::from_millis(200)), "", 5000),
    )
    .await
    .expect("wait");
    say.await.expect("task");
    assert!(got.matched);
    assert_eq!(got.ended, WaitEnd::Quiet);
    // Three ticks 60 ms apart, then 200 ms of silence.
    assert!(got.waited >= Duration::from_millis(380), "{:?}", got.waited);
    assert_eq!(got.output_tail.matches("tick").count(), 3);
}

#[tokio::test]
async fn wait_for_a_bad_pattern_is_refused_before_waiting() {
    let console = FakeConsole::new();
    for bad in ["(unclosed", &"a".repeat(257)] {
        let refused = wait_for(&*console, request(pattern(bad), "", 1000)).await;
        assert!(refused.is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn wait_for_a_takeover_ends_the_wait_at_once() {
    let console = FakeConsole::new();
    let flag = Arc::new(AtomicBool::new(false));
    let set = {
        let flag = flag.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            flag.store(true, Ordering::SeqCst);
        })
    };
    let began = Instant::now();
    let got = wait_for(
        &*console,
        WaitRequest {
            takeover: Some(flag),
            ..request(pattern("never"), "", 10_000)
        },
    )
    .await
    .expect("wait");
    set.await.expect("task");
    assert_eq!(got.ended, WaitEnd::TakenOver);
    assert!(!got.matched);
    assert!(began.elapsed() < Duration::from_millis(80 + 200));
}

// ---- login ------------------------------------------------------------------

/// Gives the answer it was built with, and counts how often it was asked.
struct Secrets {
    answer: Option<LoginAnswer>,
    asked: usize,
}

impl Secrets {
    fn typed(user: &str, password: &str) -> Self {
        Self {
            answer: Some(LoginAnswer::Credentials {
                user: user.to_owned(),
                password: WriteBytes::secret(password.as_bytes().to_vec()),
                saved: false,
            }),
            asked: 0,
        }
    }

    fn of(answer: LoginAnswer) -> Self {
        Self {
            answer: Some(answer),
            asked: 0,
        }
    }
}

impl LoginSecrets for Secrets {
    async fn ask(&mut self) -> LoginAnswer {
        self.asked += 1;
        self.answer.take().unwrap_or(LoginAnswer::Cancelled)
    }
}

fn options() -> LoginRun<'static> {
    LoginRun {
        profile: profile(),
        credential_ref: "cred://thor-a/login-0123456789abcdef",
        timeout: Duration::from_secs(5),
        takeover: None,
    }
}

fn at_login_prompt() -> Arc<FakeConsole> {
    let console = FakeConsole::new().with_login(PASSWORD);
    console.show_entry_prompt();
    console
}

#[tokio::test]
async fn login_fills_the_user_and_the_password_and_reaches_the_shell() {
    let console = at_login_prompt();
    let log = FakeLog::new(None);
    let mut secrets = Secrets::typed("root", PASSWORD);

    let report = run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut secrets,
        options(),
    )
    .await
    .expect("login");

    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(report.state_after, ConsoleState::ShellIdle);
    assert_eq!(report.user, "root");
    assert!(!report.password_was_saved);
    let wire = String::from_utf8_lossy(&console.written()).into_owned();
    assert!(wire.starts_with("root\r"), "{wire:?}");
    assert!(wire.ends_with(&format!("{PASSWORD}\r")), "{wire:?}");
}

#[tokio::test]
async fn login_events_are_approved_started_filled_finished_and_hold_no_password() {
    let console = at_login_prompt();
    let log = FakeLog::new(None);
    run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut Secrets::typed("root", PASSWORD),
        options(),
    )
    .await
    .expect("login");

    assert_eq!(
        log.types(),
        vec![
            EventType::ActionApproved,
            EventType::ActionStarted,
            EventType::CredentialFilled,
            EventType::ActionFinished
        ]
    );
    let events = log.events.lock().unwrap();
    assert_eq!(events[2].payload["purpose"], "serial_login");
    assert_eq!(
        events[2].payload["credential_ref"],
        "cred://thor-a/login-0123456789abcdef"
    );
    let all = serde_json::to_string(&events.iter().map(|e| &e.payload).collect::<Vec<_>>())
        .expect("json");
    assert!(
        !all.contains(PASSWORD),
        "the password is in an audit record"
    );
    assert!(!all.contains(&PASSWORD.len().to_string()), "its length is");
    assert_eq!(events[3].payload["status"], "succeeded");
}

/// Records how many bytes the console had received when each event was written.
struct Watching {
    console: Arc<FakeConsole>,
    seen: Mutex<Vec<(EventType, usize)>>,
    fail_on: Option<EventType>,
}

impl ActionLog for Watching {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        if self.fail_on == Some(event.event_type) {
            return Err(AuditFailure);
        }
        let len = self.console.written().len();
        self.seen.lock().unwrap().push((event.event_type, len));
        Ok(())
    }
}

#[tokio::test]
async fn login_the_fill_is_recorded_before_the_password_goes_out() {
    let console = at_login_prompt();
    let log = Watching {
        console: console.clone(),
        seen: Mutex::new(Vec::new()),
        fail_on: None,
    };
    run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut Secrets::typed("root", PASSWORD),
        options(),
    )
    .await
    .expect("login");

    let seen = log.seen.lock().unwrap();
    let filled = seen
        .iter()
        .find(|(t, _)| *t == EventType::CredentialFilled)
        .map(|(_, len)| *len)
        .expect("filled");
    assert_eq!(filled, "root\r".len(), "only the user name had gone out");
}

#[tokio::test]
async fn login_without_the_record_of_the_fill_the_password_is_never_sent() {
    let console = at_login_prompt();
    let log = Watching {
        console: console.clone(),
        seen: Mutex::new(Vec::new()),
        fail_on: Some(EventType::CredentialFilled),
    };
    let refused = run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut Secrets::typed("root", PASSWORD),
        options(),
    )
    .await;
    assert!(matches!(refused, Err(LoginError::Audit)));
    let wire = String::from_utf8_lossy(&console.written()).into_owned();
    assert!(!wire.contains(PASSWORD));
}

#[tokio::test]
async fn login_a_wrong_password_fails_once_and_is_not_retried() {
    let console = at_login_prompt();
    let log = FakeLog::new(None);
    let mut secrets = Secrets::typed("root", "not-the-password");

    let report = run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut secrets,
        options(),
    )
    .await
    .expect("login");

    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("auth_failed"));
    assert_eq!(report.state_after, ConsoleState::LoginPrompt);
    let wire = String::from_utf8_lossy(&console.written()).into_owned();
    assert_eq!(wire.matches("not-the-password").count(), 1, "one try only");
    assert_eq!(secrets.asked, 1, "no second question");
}

#[tokio::test]
async fn login_is_only_taken_at_the_login_prompt() {
    for state in [
        ConsoleState::ShellIdle,
        ConsoleState::CredentialPrompt,
        ConsoleState::Busy,
        ConsoleState::Unknown,
    ] {
        let console = at_login_prompt();
        let log = FakeLog::new(None);
        let mut secrets = Secrets::typed("root", PASSWORD);
        let refused = run_login(
            approved("act-1", "login"),
            state,
            &*console,
            &log,
            &mut secrets,
            options(),
        )
        .await;
        assert!(
            matches!(&refused, Err(LoginError::NotLoginPrompt(s)) if *s == state),
            "{refused:?}"
        );
        assert!(console.written().is_empty());
        assert!(log.types().is_empty());
        assert_eq!(
            secrets.asked, 0,
            "nobody is asked for a password for nothing"
        );
    }
}

#[tokio::test]
async fn login_without_a_credential_or_after_the_person_cancelled_sends_nothing() {
    for (answer, want) in [
        (LoginAnswer::NoCredential, "no_credential"),
        (LoginAnswer::Cancelled, "user_cancelled"),
    ] {
        let console = at_login_prompt();
        let log = FakeLog::new(None);
        let refused = run_login(
            approved("act-1", "login"),
            ConsoleState::LoginPrompt,
            &*console,
            &log,
            &mut Secrets::of(answer),
            options(),
        )
        .await
        .expect_err("refused");
        assert_eq!(refused.category(), want);
        assert!(console.written().is_empty());
        assert!(log.types().is_empty());
    }
}

#[tokio::test]
async fn login_a_password_taken_from_the_store_is_marked_as_saved() {
    let console = at_login_prompt();
    let log = FakeLog::new(None);
    let answer = LoginAnswer::Credentials {
        user: "root".to_owned(),
        password: WriteBytes::secret(PASSWORD.as_bytes().to_vec()),
        saved: true,
    };
    let report = run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut Secrets::of(answer),
        options(),
    )
    .await
    .expect("login");
    assert!(
        report.password_was_saved,
        "the caller does not offer to save it again"
    );
}

#[tokio::test]
async fn login_a_console_that_never_answers_ends_in_a_timeout() {
    // A console that is silent after the user name: nobody asks for a password.
    let console = FakeConsole::new();
    let log = FakeLog::new(None);
    let options = LoginRun {
        timeout: Duration::from_millis(200),
        ..options()
    };
    let report = run_login(
        approved("act-1", "login"),
        ConsoleState::LoginPrompt,
        &*console,
        &log,
        &mut Secrets::typed("root", PASSWORD),
        options,
    )
    .await
    .expect("login");
    assert_ne!(report.status, ActionStatus::Succeeded);
    let wire = String::from_utf8_lossy(&console.written()).into_owned();
    assert!(!wire.contains(PASSWORD), "no password prompt, no password");
}
