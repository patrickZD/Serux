//! `login`: fill a user name and a password at a serial login prompt (DESIGN.md
//! 4.9.2, 4.7, ADR-0051, T134, AC-168).
//!
//! The model asks for a login by naming a credential; it never sees the password.
//! The password comes from `LoginSecrets` (the store, or a secure input box the
//! person types into) and goes to the device as `WriteBytes::Secret`, which no log
//! records (RL-03). One try: a refused password is `auth_failed`, with no retry and
//! no second question (F-CRED-03).
//!
//! The order matters for the audit (RL-10): `action.approved`, `action.started`,
//! the user name goes out, then once the password prompt is seen `credential.filled`
//! is written, and only then the password goes out.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use serux_policy::{AiAction, Approved};
use serux_transport::{ByteLink, RxChunk};
use serux_types::event::{Actor, EventType};
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::broadcast::Receiver;

use crate::execute::{authorize, ActionEvent, ActionLog, Channel, Finish, SendPlan};
use crate::profile::Profile;
use crate::state::{ConsoleState, StateMachine};

const POLL: Duration = Duration::from_millis(50);

/// What the person (or the store) gave for a login.
pub enum LoginAnswer {
    Credentials {
        user: String,
        /// The password without a line ending. A secret: no log records it.
        password: WriteBytes,
        /// It came from the credential store, so the caller does not offer to save it.
        saved: bool,
    },
    /// The reference names nothing that is saved.
    NoCredential,
    /// The person closed the secure input box.
    Cancelled,
}

/// Where the user name and the password come from. Asked once, and only after the
/// console is known to be at a login prompt.
pub trait LoginSecrets {
    fn ask(&mut self) -> impl Future<Output = LoginAnswer> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginError {
    /// The console is not at a login prompt. Nothing was asked, recorded or sent.
    NotLoginPrompt(ConsoleState),
    NoCredential,
    UserCancelled,
    /// An audit record could not be written, so the password was not sent (RL-10).
    Audit,
    /// The person took over before anything was sent.
    Cancelled,
}

impl LoginError {
    /// The error category the model is told (DESIGN.md 4.9.2).
    pub fn category(&self) -> &'static str {
        match self {
            Self::NotLoginPrompt(_) => "console_state",
            Self::NoCredential => "no_credential",
            Self::UserCancelled => "user_cancelled",
            Self::Audit => "audit_failed",
            Self::Cancelled => "cancelled",
        }
    }
}

pub struct LoginRun<'a> {
    pub profile: &'a Profile,
    /// The reference the model named, for the audit. Not the password.
    pub credential_ref: &'a str,
    /// For the whole login, both prompts together.
    pub timeout: Duration,
    pub takeover: Option<Arc<AtomicBool>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginReport {
    pub action_id: String,
    pub status: ActionStatus,
    pub state_after: ConsoleState,
    /// `auth_failed`, `no_password_prompt`, `timeout`, `link_closed`, `taken_over`.
    pub reason: Option<String>,
    pub user: String,
    pub password_was_saved: bool,
    pub duration: Duration,
    pub finish_audited: bool,
}

/// What one wait for the next state came to.
enum Next {
    State(ConsoleState),
    TimedOut,
    TakenOver,
    Closed,
}

/// Fill the login. See the module text for the order of the steps.
pub async fn run_login<S: LoginSecrets>(
    approved: Approved<AiAction>,
    state: ConsoleState,
    link: &dyn ByteLink,
    log: &dyn ActionLog,
    secrets: &mut S,
    run: LoginRun<'_>,
) -> Result<LoginReport, LoginError> {
    if state != ConsoleState::LoginPrompt {
        return Err(LoginError::NotLoginPrompt(state));
    }
    if taken_over(&run) {
        return Err(LoginError::Cancelled);
    }
    let (user, password, saved) = match secrets.ask().await {
        LoginAnswer::Credentials {
            user,
            password,
            saved,
        } => (user, password, saved),
        LoginAnswer::NoCredential => return Err(LoginError::NoCredential),
        LoginAnswer::Cancelled => return Err(LoginError::UserCancelled),
    };
    let connection = approved.action().connection.clone();
    let ending = run.profile.line_ending.clone();
    let plan = SendPlan {
        channel: Channel::Serial,
        wire: format!("{user}{ending}").into_bytes(),
        sent_text: user.clone(),
        write_owner: "ai".to_owned(),
    };
    // Subscribe before writing, so no answer slips between the two.
    let mut rx = link.subscribe();
    let started = authorize(approved, &plan, None, log).map_err(|_| LoginError::Audit)?;
    let action_id = started.action_id().to_owned();
    let begun = Instant::now();
    let deadline = begun + run.timeout;
    let mut machine = StateMachine::new(run.profile.clone());

    let outcome = steps(
        link,
        log,
        &mut rx,
        &mut machine,
        Steps {
            plan: &plan,
            password,
            connection: &connection,
            action_id: &action_id,
            run: &run,
            deadline,
        },
    )
    .await;
    let (status, reason) = outcome.unwrap_or_else(|failed| failed);
    let finish = Finish {
        status,
        exit_code: None,
        duration_ms: u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX),
        output_bytes: 0,
        truncated_bytes: 0,
        async_kernel_lines: 0,
        reason: reason.map(str::to_owned),
    };
    let reason = finish.reason.clone();
    let finish_audited = started.finish(log, finish).is_ok();
    if reason.as_deref() == Some("audit_failed") {
        return Err(LoginError::Audit);
    }
    Ok(LoginReport {
        action_id,
        status,
        state_after: machine.state(),
        reason,
        user,
        password_was_saved: saved,
        duration: begun.elapsed(),
        finish_audited,
    })
}

struct Steps<'a> {
    plan: &'a SendPlan,
    password: WriteBytes,
    connection: &'a str,
    action_id: &'a str,
    run: &'a LoginRun<'a>,
    deadline: Instant,
}

type Done = (ActionStatus, Option<&'static str>);

/// The user name, the wait for the password prompt, the record, the password, the
/// wait for the result. `Err` is a failure that ends the login; both arms carry the
/// status for `action.finished`.
async fn steps(
    link: &dyn ByteLink,
    log: &dyn ActionLog,
    rx: &mut Receiver<RxChunk>,
    machine: &mut StateMachine,
    s: Steps<'_>,
) -> Result<Done, Done> {
    let write_failed = (ActionStatus::Unknown, Some("link_closed"));
    link.write(WriteBytes::Plain(s.plan.wire.clone()))
        .map_err(|_| write_failed)?;

    // The prompt that asks for the password.
    loop {
        match next_state(rx, machine, s.deadline, s.run).await {
            Next::State(ConsoleState::CredentialPrompt) => break,
            Next::State(ConsoleState::ShellIdle | ConsoleState::LoginPrompt) => {
                return Err((ActionStatus::Failed, Some("no_password_prompt")));
            }
            Next::State(_) => {}
            Next::TimedOut => return Err((ActionStatus::TimedOut, Some("timeout"))),
            Next::TakenOver => return Err((ActionStatus::Unknown, Some("taken_over"))),
            Next::Closed => return Err(write_failed),
        }
    }

    // The fill is on record before the password goes out (RL-10).
    let filled = ActionEvent {
        action_id: s.action_id.to_owned(),
        connection: s.connection.to_owned(),
        event_type: EventType::CredentialFilled,
        actor: Actor::System,
        payload: json!({ "purpose": "serial_login", "credential_ref": s.run.credential_ref }),
    };
    log.append(filled)
        .map_err(|_| (ActionStatus::Failed, Some("audit_failed")))?;
    send_secret(
        link,
        &s.password,
        &s.run.profile.line_ending,
        s.run.profile.char_delay_ms,
    )
    .await
    .map_err(|()| write_failed)?;
    drop(s.password);

    // One try: whatever comes back is the answer.
    loop {
        match next_state(rx, machine, s.deadline, s.run).await {
            Next::State(ConsoleState::ShellIdle) => return Ok((ActionStatus::Succeeded, None)),
            Next::State(ConsoleState::LoginPrompt | ConsoleState::CredentialPrompt) => {
                return Err((ActionStatus::Failed, Some("auth_failed")));
            }
            Next::State(_) => {}
            Next::TimedOut => return Err((ActionStatus::TimedOut, Some("timeout"))),
            Next::TakenOver => return Err((ActionStatus::Unknown, Some("taken_over"))),
            Next::Closed => return Err(write_failed),
        }
    }
}

/// Send the password and the line ending as a secret, one byte at a time when the
/// profile asks for a delay. The buffer is zeroed when it is dropped.
async fn send_secret(
    link: &dyn ByteLink,
    password: &WriteBytes,
    ending: &str,
    delay_ms: u64,
) -> Result<(), ()> {
    let mut line = Vec::with_capacity(password.as_slice().len() + ending.len());
    line.extend_from_slice(password.as_slice());
    line.extend_from_slice(ending.as_bytes());
    // `WriteBytes` zeroes its buffer when it is dropped, on every path out.
    let whole = WriteBytes::secret(line);
    if delay_ms == 0 {
        return link
            .write(WriteBytes::secret(whole.as_slice().to_vec()))
            .map_err(|_| ());
    }
    for byte in whole.as_slice() {
        link.write(WriteBytes::secret(vec![*byte]))
            .map_err(|_| ())?;
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
    }
    Ok(())
}

fn taken_over(run: &LoginRun<'_>) -> bool {
    run.takeover
        .as_ref()
        .is_some_and(|f| f.load(Ordering::SeqCst))
}

/// Read output until the state changes, the time is up, or the person takes over.
async fn next_state(
    rx: &mut Receiver<RxChunk>,
    machine: &mut StateMachine,
    deadline: Instant,
    run: &LoginRun<'_>,
) -> Next {
    let began = Instant::now();
    loop {
        if taken_over(run) {
            return Next::TakenOver;
        }
        let now = Instant::now();
        if now >= deadline {
            return Next::TimedOut;
        }
        let wake = (now + POLL).min(deadline);
        match tokio::time::timeout_at(wake.into(), rx.recv()).await {
            Ok(Ok(chunk)) => {
                let at = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
                if let Some(state) = machine.feed(&chunk.bytes, at) {
                    return Next::State(state);
                }
            }
            Ok(Err(RecvError::Lagged(_))) | Err(_) => {}
            Ok(Err(RecvError::Closed)) => return Next::Closed,
        }
    }
}
