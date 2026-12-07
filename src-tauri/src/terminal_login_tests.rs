//! `login` on a terminal (T138, DESIGN.md 4.9.2, ADR-0051, RL-03, RL-10): the
//! password reaches the console and nothing else, the audit is written first, and
//! the lease is let go however the call ends.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_console::{
    ActionEvent, ActionLog, AuditFailure, ConsoleState, Denied, Holder, LoginAnswer, LoginError,
    LoginSecrets,
};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::ByteLink;
use serux_types::event::EventType;
use serux_types::permission::Mode;
use serux_types::risk::Risk;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;

use super::exec::{LoginFail, LoginTry};
use super::*;

const PASSWORD: &str = "CANARY-login-pw-3f9a";

fn approved() -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-l".into(),
        connection: "com:thor".into(),
        command: "thor-root".into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit_fixed(
            action,
            Risk::R1,
            Source::Ai,
            &ctx,
            Nonce::from_random([6; 16]),
        )
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        other => panic!("auto mode lets R1 through, got {other:?}"),
    }
}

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
    fn text(&self) -> String {
        serde_json::to_string(
            &self
                .events
                .lock()
                .unwrap()
                .iter()
                .map(|e| &e.payload)
                .collect::<Vec<_>>(),
        )
        .expect("json")
    }
}

/// Answers the first question with `answer`, then cancels.
struct Secrets(Option<LoginAnswer>);

impl LoginSecrets for Secrets {
    async fn ask(&mut self) -> LoginAnswer {
        self.0.take().unwrap_or(LoginAnswer::Cancelled)
    }
}

fn credentials(password: &str) -> Secrets {
    Secrets(Some(LoginAnswer::Credentials {
        user: "root".into(),
        password: WriteBytes::secret(password.as_bytes().to_vec()),
        saved: false,
    }))
}

/// A session on a console that asks for a login, with what it prints fed to the
/// state machine as the stream of a window does.
fn at_login() -> (Sessions, Arc<Session>, Arc<FakeConsole>) {
    let console = FakeConsole::new().with_login(PASSWORD);
    let sessions = Sessions::default();
    let link: Arc<dyn ByteLink> = console.clone();
    sessions
        .attach("com:thor", Arc::clone(&link), Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    let mut rx = link.subscribe();
    let feed = Arc::clone(&session);
    tokio::spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            feed.note_output(&chunk.bytes);
        }
    });
    console.show_entry_prompt();
    (sessions, session, console)
}

async fn until(session: &Session, want: ConsoleState) {
    for _ in 0..200 {
        if session.console_state() == want {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "the console never reached {want:?}: {:?}",
        session.console_state()
    );
}

fn attempt<'a>(log: &'a Log) -> LoginTry<'a> {
    LoginTry {
        id: "com:thor",
        approved: approved(),
        credential_ref: "thor-root",
        timeout: Duration::from_secs(5),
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
fn login_the_right_password_reaches_the_shell_and_the_lease_is_given_back() {
    runtime().block_on(async {
        let (sessions, session, _console) = at_login();
        until(&session, ConsoleState::LoginPrompt).await;
        let log = Log::default();
        let mut secrets = credentials(PASSWORD);

        let report = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect("login");

        assert_eq!(report.status, ActionStatus::Succeeded);
        assert_eq!(report.state_after, ConsoleState::ShellIdle);
        assert_eq!(holder(&sessions), "user");
    });
}

#[test]
fn login_the_password_is_nowhere_in_the_audit() {
    runtime().block_on(async {
        let (sessions, session, _console) = at_login();
        until(&session, ConsoleState::LoginPrompt).await;
        let log = Log::default();
        let mut secrets = credentials(PASSWORD);

        sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect("login");

        assert!(log.types().contains(&EventType::ActionApproved));
        assert!(!log.text().contains(PASSWORD), "RL-03: {}", log.text());
    });
}

#[test]
fn login_a_wrong_password_fails_once_and_says_why() {
    runtime().block_on(async {
        let (sessions, session, _console) = at_login();
        until(&session, ConsoleState::LoginPrompt).await;
        let log = Log::default();
        let mut secrets = credentials("not-the-password");

        let report = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect("an answer");

        assert_eq!(report.status, ActionStatus::Failed);
        assert_eq!(report.reason.as_deref(), Some("auth_failed"));
        assert_eq!(holder(&sessions), "user");
    });
}

#[test]
fn login_no_saved_credential_and_a_cancelled_box_send_nothing() {
    runtime().block_on(async {
        for (answer, check) in [
            (
                LoginAnswer::NoCredential,
                (|e: &LoginFail| matches!(e, LoginFail::Login(LoginError::NoCredential)))
                    as fn(&LoginFail) -> bool,
            ),
            (LoginAnswer::Cancelled, |e: &LoginFail| {
                matches!(e, LoginFail::Login(LoginError::UserCancelled))
            }),
        ] {
            let (sessions, session, console) = at_login();
            until(&session, ConsoleState::LoginPrompt).await;
            let before = console.written().len();
            let log = Log::default();
            let mut secrets = Secrets(Some(answer));

            let err = sessions
                .login_ai(attempt(&log), &mut secrets)
                .await
                .expect_err("no login");

            assert!(check(&err), "{err:?}");
            assert_eq!(console.written().len(), before, "nothing was typed");
            assert_eq!(holder(&sessions), "user");
        }
    });
}

#[test]
fn login_is_refused_away_from_a_login_prompt_and_asks_nothing() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let sessions = Sessions::default();
        let link: Arc<dyn ByteLink> = console.clone();
        sessions
            .attach("com:thor", link, Box::new(|| {}))
            .expect("attach");
        sessions
            .get("com:thor")
            .expect("session")
            .note_output(b"root@thor:~# ");
        let log = Log::default();
        let mut secrets = credentials(PASSWORD);

        let err = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect_err("not at a login prompt");

        assert!(
            matches!(
                err,
                LoginFail::Login(LoginError::NotLoginPrompt(ConsoleState::ShellIdle))
            ),
            "{err:?}"
        );
        assert!(console.written().is_empty());
        assert!(log.types().is_empty());
    });
}

#[test]
fn login_waits_for_nobody_else_to_hold_the_connection() {
    runtime().block_on(async {
        let (sessions, session, console) = at_login();
        until(&session, ConsoleState::LoginPrompt).await;
        sessions
            .acquire_ai_keys("com:thor", "act-other", "enter")
            .expect("someone else holds it");
        let before = console.written().len();
        let log = Log::default();
        let mut secrets = credentials(PASSWORD);

        let err = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect_err("held");

        assert!(
            matches!(err, LoginFail::Denied(Denied::Held(Holder::AiAction(_)))),
            "{err:?}"
        );
        assert_eq!(console.written().len(), before);
    });
}

#[test]
fn login_the_audit_that_cannot_be_written_stops_it_before_the_password() {
    runtime().block_on(async {
        let (sessions, session, console) = at_login();
        until(&session, ConsoleState::LoginPrompt).await;
        let before = console.written().len();
        let log = Log {
            refuse: true,
            ..Log::default()
        };
        let mut secrets = credentials(PASSWORD);

        let err = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect_err("audit");

        assert!(
            matches!(err, LoginFail::Login(LoginError::Audit)),
            "{err:?}"
        );
        let typed = &console.written()[before..];
        assert!(
            !String::from_utf8_lossy(typed).contains(PASSWORD),
            "the password was not sent (RL-10)"
        );
        assert_eq!(holder(&sessions), "user");
    });
}

#[test]
fn login_waits_for_the_prompt_when_the_console_is_busy() {
    // The login prompt appears a short while after the call, like a reboot
    // that is still printing boot output. The wait inside login_ai polls
    // until the state machine reaches LoginPrompt.
    runtime().block_on(async {
        let console = FakeConsole::new().with_login(PASSWORD);
        let sessions = Sessions::default();
        let link: Arc<dyn ByteLink> = console.clone();
        sessions
            .attach("com:thor", Arc::clone(&link), Box::new(|| {}))
            .expect("attach");
        let session = sessions.get("com:thor").expect("session");
        let mut rx = link.subscribe();
        let feed = Arc::clone(&session);
        tokio::spawn(async move {
            while let Ok(chunk) = rx.recv().await {
                feed.note_output(&chunk.bytes);
            }
        });
        // Drive the state to Busy: show a prompt, then output after it.
        console.say("root@thor:~# ");
        until(&session, ConsoleState::ShellIdle).await;
        console.say("reboot\r\n");
        until(&session, ConsoleState::Busy).await;
        // After a short delay, the login prompt appears (like a reboot
        // finishing).
        let c = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            c.show_entry_prompt();
        });
        let log = Log::default();
        let mut secrets = credentials(PASSWORD);

        let report = sessions
            .login_ai(attempt(&log), &mut secrets)
            .await
            .expect("login should wait for the prompt");

        assert_eq!(report.status, ActionStatus::Succeeded);
        assert_eq!(report.state_after, ConsoleState::ShellIdle);
    });
}

/// A session whose screen model has been fed `text`, as the stream of a window does.
fn session_showing(text: &str) -> Arc<Session> {
    use crate::term_model::TermModel;
    let sessions = Sessions::default();
    let link: Arc<dyn ByteLink> = FakeConsole::new();
    sessions
        .attach("com:thor", link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    let model = TermModel::new("thor-a", "com:thor");
    sessions.bind_model("com:thor", Arc::clone(&model));
    model.feed(time::OffsetDateTime::now_utc(), text.as_bytes());
    session
}

#[test]
fn login_screen_a_prompt_that_boot_noise_scrolled_past_still_counts() {
    let session = session_showing(
        "ms-1826 login: [   17.146] wlan: dp_rxdma_ring_config
[   17.356] ax88179: failed
",
    );
    assert!(session.screen_shows_login_prompt());
}

#[test]
fn login_screen_a_login_that_a_shell_prompt_followed_does_not_count() {
    let session = session_showing(
        "ms-1826 login: user
Password: 
user@ms-1826:~$ ",
    );
    assert!(!session.screen_shows_login_prompt());
}

#[test]
fn login_screen_without_any_login_line_does_not_count() {
    let session = session_showing(
        "[    9.4] cnss: PCI device not probed yet
",
    );
    assert!(!session.screen_shows_login_prompt());
}
