//! An approved AI command on a terminal: a serial port, or the PTY shell of an
//! SSH connection (T137, DESIGN.md 4.7, 4.6.3).
//!
//! A child of `terminal` so it reaches the session's private parts. It takes
//! the write lease, starts the fold of the sentinel wrapping, runs the command
//! and lets both go again, whatever happens, including when the future is
//! dropped by a stop (RL-05).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serux_console::{
    execute, run_login, run_serial, ActionLog, Channel as WireChannel, ConsoleState, Denied,
    ExecError, Finish, LoginError, LoginReport, LoginRun, LoginSecrets, SendPlan, SerialError,
    SerialReport, SerialRun, SerialSudo, TakeoverFlag,
};
use serux_policy::{AiAction, Approved};
use serux_types::status::ActionStatus;

use super::{LeaseError, Session, Sessions};

/// `<INTERRUPT_GRACE_MS>` (tasks/v0.3/spec.md).
const INTERRUPT_GRACE: Duration = Duration::from_millis(2000);

/// What typing keys needs besides the approval.
pub struct KeysRun<'a> {
    pub id: &'a str,
    pub approved: Approved<AiAction>,
    /// The bytes of the keys, as a terminal sends them.
    pub bytes: Vec<u8>,
    /// What the audit and the banner say: the key names, or the text.
    pub sent_text: String,
    pub channel: WireChannel,
    /// How long the console is given to answer before the keys are called done.
    pub settle: Duration,
    pub log: &'a dyn ActionLog,
}

/// What came of typing keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysReport {
    pub action_id: String,
    /// Always `unknown`: keys have no end signal (DESIGN.md 3.5, RL-09).
    pub status: ActionStatus,
    pub taken_over: bool,
    /// `false` when `action.finished` could not be written. The keys were sent.
    pub finish_audited: bool,
    /// The console state once it had settled.
    pub state_after: ConsoleState,
}

/// Why nothing was typed.
#[derive(Debug)]
pub enum KeysError {
    NoSession,
    /// Someone else holds the connection, or the person is typing.
    Denied(Denied),
    /// The audit could not be written (nothing was sent), or the link refused.
    Exec(ExecError),
}

/// How often a takeover is looked for while the console settles (RL-05).
const SETTLE_POLL: Duration = Duration::from_millis(20);

/// Wait `settle`, or less when the person takes over. `true` for a takeover.
async fn wait_or_takeover(flag: &TakeoverFlag, settle: Duration) -> bool {
    let end = Instant::now() + settle;
    while Instant::now() < end {
        if flag.load(Ordering::SeqCst) {
            return true;
        }
        tokio::time::sleep(SETTLE_POLL.min(end - Instant::now())).await;
    }
    flag.load(Ordering::SeqCst)
}

/// What a terminal run needs besides the approval.
pub struct TermRun<'a> {
    pub id: &'a str,
    pub approved: Approved<AiAction>,
    /// The command as it is sent, which is what was approved.
    pub command: &'a str,
    pub timeout: Duration,
    /// Letters and digits only, fresh for this action.
    pub nonce: &'a str,
    pub channel: WireChannel,
    pub log: &'a dyn ActionLog,
    /// Where the password for a `sudo` prompt comes from; `None` where there is none to
    /// give, and a `sudo` command then waits for its timeout (ADR-0058).
    pub sudo: Option<SudoSource<'a>>,
}

/// What `run_ai` needs to answer a `sudo` prompt: a fresh nonce and the password source.
pub struct SudoSource<'a> {
    /// Letters and digits only, fresh for this action, and not the sentinel's.
    pub nonce: &'a str,
    pub secret: crate::sudo_secret::SudoSecret,
}

/// Why nothing ran.
#[derive(Debug)]
pub enum TermError {
    NoSession,
    /// Someone else holds the connection, it is not at a prompt, or the person
    /// is typing.
    Denied(Denied),
    Run(SerialError),
}

/// Lets go of the lease and the fold when the run ends or is dropped.
struct Cleanup<'a> {
    sessions: &'a Sessions,
    session: Arc<Session>,
    id: &'a str,
    action_id: String,
    folding: bool,
}

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        if self.folding {
            // What the fold still held is an echo that never completed; the
            // record has the raw bytes, so only the window loses it.
            let _ = self.session.end_fold();
        }
        self.sessions.release_ai(self.id, &self.action_id);
    }
}

/// What a login needs besides the approval and where the secrets come from.
pub struct LoginTry<'a> {
    pub id: &'a str,
    pub approved: Approved<AiAction>,
    /// The name the model gave, for the audit. Never the password.
    pub credential_ref: &'a str,
    /// For the whole login, both prompts together.
    pub timeout: Duration,
    pub log: &'a dyn ActionLog,
}

/// Why no login was tried.
#[derive(Debug)]
pub enum LoginFail {
    NoSession,
    /// Someone else holds the connection, or the person is typing.
    Denied(Denied),
    /// Not at a login prompt, no credential, the box was cancelled, or the audit
    /// could not be written. Nothing was typed.
    Login(LoginError),
}

impl Sessions {
    /// Log in on the terminal `try.id` (T138, ADR-0051). Same lease as keys: nobody
    /// else holds it and the person has stopped typing; whether the console is at a
    /// login prompt is for `run_login` to judge. The password goes from `secrets`
    /// to the link as a secret and nowhere else (RL-03), after the audit is written
    /// (RL-10), and the lease is let go however this ends, including when the future
    /// is dropped by a stop (RL-05).
    pub(crate) async fn login_ai<S: LoginSecrets + Send>(
        &self,
        attempt: LoginTry<'_>,
        secrets: &mut S,
    ) -> Result<LoginReport, LoginFail> {
        let session = self.get(attempt.id).ok_or(LoginFail::NoSession)?;
        let action_id = attempt.approved.action().id.clone();
        let flag = self
            .acquire_ai_keys(attempt.id, &action_id, "login")
            .map_err(|e| match e {
                LeaseError::NoSession => LoginFail::NoSession,
                LeaseError::Denied(d) => LoginFail::Denied(d),
            })?;
        let _cleanup = Cleanup {
            sessions: self,
            session: Arc::clone(&session),
            id: attempt.id,
            action_id,
            folding: false,
        };
        let profile = session.profile.clone();
        // Wait for the login prompt if the console is still busy, booting or
        // unknown (e.g. right after a reboot). The state machine transitions to
        // LoginPrompt once it sees the `login:` line, but the AI may call
        // `login` before the boot output has finished. Poll until the prompt
        // appears, up to the action's own timeout.
        let state = wait_for_login_prompt(&session, &attempt).await?;
        run_login(
            attempt.approved,
            state,
            &*session.link,
            attempt.log,
            secrets,
            LoginRun {
                profile: &profile,
                credential_ref: attempt.credential_ref,
                timeout: attempt.timeout,
                takeover: Some(flag),
            },
        )
        .await
        .map_err(LoginFail::Login)
    }

    /// Type approved keys into the terminal `run.id` (T138). The audit is written
    /// before the bytes (`serux_console::execute`, RL-10), the lease is the same
    /// one a command takes, and it is let go however this ends, including when the
    /// future is dropped by a stop (RL-05).
    ///
    /// A key has no end signal, so the result is only what was observed: bytes were
    /// sent and then the console was given `run.settle` to answer, so the status is
    /// `unknown` and never `succeeded` (RL-09). The caller reads the console state
    /// afterwards to say what the keys did.
    pub(crate) async fn type_ai(&self, run: KeysRun<'_>) -> Result<KeysReport, KeysError> {
        let session = self.get(run.id).ok_or(KeysError::NoSession)?;
        let action_id = run.approved.action().id.clone();
        let flag = self
            .acquire_ai_keys(run.id, &action_id, &run.sent_text)
            .map_err(|e| match e {
                LeaseError::NoSession => KeysError::NoSession,
                LeaseError::Denied(d) => KeysError::Denied(d),
            })?;
        let _cleanup = Cleanup {
            sessions: self,
            session: Arc::clone(&session),
            id: run.id,
            action_id,
            folding: false,
        };
        let plan = SendPlan {
            channel: run.channel,
            wire: run.bytes,
            sent_text: run.sent_text,
            write_owner: "ai".to_owned(),
        };
        let began = Instant::now();
        let started =
            execute(run.approved, plan, &*session.link, run.log).map_err(KeysError::Exec)?;
        let action_id = started.action_id().to_owned();
        let taken_over = wait_or_takeover(&flag, run.settle).await;
        let status = ActionStatus::Unknown;
        let reason = taken_over.then(|| "taken_over".to_owned());
        let finish_audited = started
            .finish(
                run.log,
                Finish {
                    status,
                    exit_code: None,
                    duration_ms: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                    output_bytes: 0,
                    truncated_bytes: 0,
                    async_kernel_lines: 0,
                    reason,
                },
            )
            .is_ok();
        Ok(KeysReport {
            action_id,
            status,
            taken_over,
            finish_audited,
            state_after: session.console_state(),
        })
    }

    /// Run one approved command on the terminal `run.id`.
    pub(crate) async fn run_ai(&self, run: TermRun<'_>) -> Result<SerialReport, TermError> {
        let session = self.get(run.id).ok_or(TermError::NoSession)?;
        let action_id = run.approved.action().id.clone();
        let flag = self
            .acquire_ai(run.id, &action_id, run.command)
            .map_err(|e| match e {
                LeaseError::NoSession => TermError::NoSession,
                LeaseError::Denied(d) => TermError::Denied(d),
            })?;
        // A sudo command is typed rewritten, so that is what the console echoes.
        let typed = run
            .sudo
            .as_ref()
            .and_then(|s| serux_console::rewrite_for_echo(run.command, s.nonce))
            .unwrap_or_else(|| run.command.to_owned());
        let folding = session.begin_fold(run.command, &typed, run.nonce);
        let _cleanup = Cleanup {
            sessions: self,
            session: Arc::clone(&session),
            id: run.id,
            action_id,
            folding,
        };
        let profile = session.profile.clone();
        let credential_ref = run.sudo.as_ref().map(|s| s.secret.credential_ref());
        let mut ask = run.sudo.as_ref().map(|s| {
            let secret = s.secret.clone();
            move || -> serux_transport::ssh::SecretFuture {
                let mut secret = secret.clone();
                Box::pin(async move { secret.fetch().await })
            }
        });
        let sudo = match (run.sudo.as_ref(), ask.as_mut(), credential_ref.as_deref()) {
            (Some(s), Some(password), Some(credential_ref)) => Some(SerialSudo {
                nonce: s.nonce,
                credential_ref,
                password,
            }),
            _ => None,
        };
        let mut report = run_serial(
            run.approved,
            run.command,
            session.console_state(),
            &*session.link,
            run.log,
            SerialRun {
                profile: &profile,
                nonce: run.nonce,
                timeout: run.timeout,
                grace: INTERRUPT_GRACE,
                takeover: Some(flag),
                channel: run.channel,
                sudo,
            },
        )
        .await
        .map_err(TermError::Run)?;

        mark_reboot(&mut report, session.console_state());
        Ok(report)
    }
}

/// A command that ended without its end marker (`timeout`, `link_closed`) while the
/// console now shows boot output or nothing recognisable most likely rebooted the
/// device. That is an observed console state, not a result: the status becomes
/// `unknown` and the exit code stays empty (RL-09). The audit `action.finished` was
/// written inside `run_serial` and keeps the original reason.
fn mark_reboot(report: &mut SerialReport, state_now: ConsoleState) {
    let unfinished = matches!(report.reason.as_deref(), Some("timeout" | "link_closed"));
    if unfinished && matches!(state_now, ConsoleState::BootLog | ConsoleState::Unknown) {
        report.status = ActionStatus::Unknown;
        report.exit_code = None;
        report.reason = Some("reboot_detected".to_owned());
    }
}

/// Poll the console state until it reaches `LoginPrompt`, or return the
/// current state immediately when it is already there. States that might
/// precede a login prompt (`Busy`, `BootLog`, `Unknown`) are waited out up
/// to the action's timeout. Any other state is returned as-is so that
/// `run_login` can reject it with its own error.
async fn wait_for_login_prompt(
    session: &Session,
    attempt: &LoginTry<'_>,
) -> Result<ConsoleState, LoginFail> {
    let begun = Instant::now();
    // On noisy serial consoles, kernel dmesg interleaves with the login
    // prompt. The state machine may flash through LoginPrompt and back to
    // Busy between two polls. `saw_login_prompt_since` checks the atomic
    // timestamp that `note_output` sets each time the state machine enters
    // LoginPrompt, so a prompt that appeared for only a few milliseconds is
    // never missed.
    loop {
        let state = session.console_state();
        match state {
            ConsoleState::LoginPrompt => return Ok(state),
            ConsoleState::Busy | ConsoleState::BootLog | ConsoleState::Unknown => {
                if session.saw_login_prompt_since(begun) {
                    return Ok(ConsoleState::LoginPrompt);
                }
            }
            // Anything else (ShellIdle, CredentialPrompt, Pager, …) is
            // returned unchanged: `run_login` decides what to do with it.
            other => return Ok(other),
        }
        if begun.elapsed() >= attempt.timeout {
            if session.saw_login_prompt_since(begun) {
                return Ok(ConsoleState::LoginPrompt);
            }
            return Ok(state);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod reboot_tests {
    use super::*;

    fn report(status: ActionStatus, reason: Option<&str>) -> SerialReport {
        SerialReport {
            action_id: "a1".to_owned(),
            channel: WireChannel::Serial,
            status,
            exit_code: None,
            reason: reason.map(str::to_owned),
            output: String::new(),
            async_kernel_lines: 0,
            duration: Duration::from_millis(1),
            finish_audited: true,
            release_write_lease: false,
        }
    }

    #[test]
    fn timeout_or_closed_link_with_boot_state_is_reboot_detected() {
        for reason in ["timeout", "link_closed"] {
            for state in [ConsoleState::BootLog, ConsoleState::Unknown] {
                let mut r = report(ActionStatus::TimedOut, Some(reason));
                mark_reboot(&mut r, state);
                assert_eq!(r.reason.as_deref(), Some("reboot_detected"));
                assert_eq!(r.status, ActionStatus::Unknown);
                assert_eq!(r.exit_code, None);
            }
        }
    }

    #[test]
    fn other_states_and_reasons_are_left_alone() {
        let mut r = report(ActionStatus::TimedOut, Some("timeout"));
        mark_reboot(&mut r, ConsoleState::ShellIdle);
        assert_eq!(r.reason.as_deref(), Some("timeout"));
        assert_eq!(r.status, ActionStatus::TimedOut);

        for reason in ["taken_over", "write_failed", "output_limit"] {
            let mut r = report(ActionStatus::Unknown, Some(reason));
            mark_reboot(&mut r, ConsoleState::BootLog);
            assert_eq!(r.reason.as_deref(), Some(reason));
        }

        let mut done = report(ActionStatus::Succeeded, None);
        done.exit_code = Some(0);
        mark_reboot(&mut done, ConsoleState::BootLog);
        assert_eq!(done.status, ActionStatus::Succeeded);
        assert_eq!(done.exit_code, Some(0));
    }
}
