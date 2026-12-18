//! An approved command on an SSH exec channel (DESIGN.md 4.4, 4.13, T128, T129).
//!
//! The second public way to send for the AI, next to `execute` for a byte link. It
//! takes an `Approved<AiAction>`, writes the audit records first (`authorize`),
//! runs the command, maps what was observed to one of the action states, and
//! writes `action.finished`. An exit code exists only when the server sent one
//! (RL-09). A command that starts with `sudo` gets its password written when the
//! action's own prompt appears (`sudo.rs`).

use std::future::Future;
use std::time::{Duration, Instant};

use serux_policy::{AiAction, Approved};
use serux_transport::ssh::{
    ExecControl, ExecLimits, ExecOutcome, ExecResult, SecretFuture, SshError, SshLink,
};
use serux_types::frame::Stream;
use serux_types::status::ActionStatus;

use crate::execute::{authorize, ActionLog, ExecError, Finish, SendPlan};
use crate::sudo::{self, PromptWatcher};

/// Something that can run one command on an exec channel. `SshLink` is the real
/// one; tests use a fake.
pub trait ExecChannel {
    fn exec_driven(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) -> ExecControl + Send),
        secret: &mut (dyn FnMut() -> SecretFuture + Send),
    ) -> impl Future<Output = Result<ExecResult, SshError>> + Send;
}

impl ExecChannel for SshLink {
    fn exec_driven(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) -> ExecControl + Send),
        secret: &mut (dyn FnMut() -> SecretFuture + Send),
    ) -> impl Future<Output = Result<ExecResult, SshError>> + Send {
        SshLink::exec_driven(self, command, limits, on_output, secret)
    }
}

/// What a command that starts with `sudo` needs.
pub struct SudoSupport<'a> {
    /// A fresh random value for this action; letters and digits only.
    pub nonce: &'a str,
    /// Called at the first prompt. `None` means there is no password to give (the
    /// person cancelled the secure input, or none is saved): the run is stopped.
    /// Build the answer with `password_line` so it is a secret.
    pub password: &'a mut (dyn FnMut() -> SecretFuture + Send),
}

/// What came of an action that was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecReport {
    pub action_id: String,
    pub status: ActionStatus,
    /// Set only when the server reported an exit code.
    pub exit_code: Option<i32>,
    /// Why, when the status needs a word: `timeout`, `signal:KILL`,
    /// `channel_open_failed`, `auth_failed`, `user_cancelled`.
    pub reason: Option<String>,
    /// The head and tail of each stream; `None` when the channel never started.
    pub result: Option<ExecResult>,
    pub duration: Duration,
    /// `false` when `action.finished` could not be written. The command already
    /// ran, so the result is still returned, and the caller raises the alarm.
    pub finish_audited: bool,
}

/// The plan as it will be sent, what it was before the rewrite, and the watcher
/// for the action's prompt.
struct Prepared {
    plan: SendPlan,
    original: Option<String>,
    watcher: Option<PromptWatcher>,
}

fn prepare(mut plan: SendPlan, nonce: Option<&str>) -> Result<Prepared, ExecError> {
    let command = String::from_utf8(plan.wire.clone()).map_err(|_| ExecError::NotText)?;
    let Some(nonce) = nonce else {
        return Ok(Prepared {
            plan,
            original: None,
            watcher: None,
        });
    };
    let marker = sudo::marker(nonce).ok_or(ExecError::BadNonce)?;
    let Some(rewritten) = sudo::rewrite(&command, &marker) else {
        return Ok(Prepared {
            plan,
            original: None,
            watcher: None,
        });
    };
    // The audit text gets the same rewrite, so it shows what was sent (RL-10).
    plan.sent_text = sudo::rewrite(&plan.sent_text, &marker).unwrap_or(plan.sent_text);
    plan.wire = rewritten.into_bytes();
    Ok(Prepared {
        plan,
        original: Some(command),
        watcher: Some(PromptWatcher::new(&marker)),
    })
}

/// Records `action.approved` and `action.started`, runs `plan.wire` as the command,
/// then records `action.finished`.
///
/// `on_output` gets every chunk as it arrives so the caller can keep the whole
/// output in the session log. On `ExecError::Audit` the command was not started.
/// With `sudo`, a command that starts with `sudo` is rewritten and gets its
/// password at the action's prompt; a second prompt is a wrong password, the
/// channel is closed, and the action is `failed` with `auth_failed`, no retry.
pub async fn run_ssh_exec<C: ExecChannel>(
    approved: Approved<AiAction>,
    plan: SendPlan,
    channel: &C,
    log: &dyn ActionLog,
    limits: ExecLimits,
    on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
    sudo: Option<SudoSupport<'_>>,
) -> Result<ExecReport, ExecError> {
    let (nonce, password) = match sudo {
        Some(s) => (Some(s.nonce), Some(s.password)),
        None => (None, None),
    };
    let Prepared {
        plan,
        original,
        mut watcher,
    } = prepare(plan, nonce)?;
    let command = String::from_utf8_lossy(&plan.wire).into_owned();
    let started = authorize(approved, &plan, original.as_deref(), log)?;
    let begun = Instant::now();
    let mut wrong_password = false;
    let mut prompts = 0u32;
    let mut watch = |stream: Stream, bytes: &[u8]| {
        on_output(stream, bytes);
        let Some(found) = watcher.as_mut().filter(|_| stream == Stream::Stderr) else {
            return ExecControl::Continue;
        };
        match found.feed(bytes) {
            0 => ExecControl::Continue,
            n => {
                prompts += n;
                if prompts == 1 {
                    ExecControl::NeedSecret
                } else {
                    wrong_password = true;
                    ExecControl::Stop
                }
            }
        }
    };
    let mut nothing = sudo::no_password;
    let secret: &mut (dyn FnMut() -> SecretFuture + Send) = match password {
        Some(given) => given,
        None => &mut nothing,
    };
    let ran = channel
        .exec_driven(&command, limits, &mut watch, secret)
        .await;
    let duration = begun.elapsed();
    let (status, exit_code, reason, result) = match ran {
        Ok(mut result) => {
            // The prompt marker is Serux's own, not device output: the model and the
            // action card never see it (DESIGN.md 4.8.5).
            result.stderr.head = sudo::strip_markers(&result.stderr.head);
            result.stderr.tail = sudo::strip_markers(&result.stderr.tail);
            let (status, exit_code, reason) = classify(&result.outcome, wrong_password);
            (status, exit_code, reason, Some(result))
        }
        // The channel could not be opened or started, so the command did not run.
        Err(_) => (
            ActionStatus::Failed,
            None,
            Some("channel_open_failed".to_owned()),
            None,
        ),
    };
    let finish = Finish {
        status,
        exit_code,
        duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        output_bytes: result.as_ref().map_or(0, output_bytes),
        truncated_bytes: result.as_ref().map_or(0, omitted_bytes),
        async_kernel_lines: 0,
        reason: reason.clone(),
    };
    let action_id = started.action_id().to_owned();
    let finish_audited = started.finish(log, finish).is_ok();
    Ok(ExecReport {
        action_id,
        status,
        exit_code,
        reason,
        result,
        duration,
        finish_audited,
    })
}

/// The state, exit code and reason for what the channel showed (DESIGN.md 3.5).
fn classify(
    outcome: &ExecOutcome,
    wrong_password: bool,
) -> (ActionStatus, Option<i32>, Option<String>) {
    match outcome {
        ExecOutcome::Exited(0) => (ActionStatus::Succeeded, Some(0), None),
        ExecOutcome::Exited(code) => (ActionStatus::Failed, Some(*code), None),
        ExecOutcome::Signaled(name) => (ActionStatus::Failed, None, Some(format!("signal:{name}"))),
        ExecOutcome::Unknown => (ActionStatus::Unknown, None, None),
        // The remote process may still be running; the caller says so to the model.
        ExecOutcome::TimedOut => (ActionStatus::TimedOut, None, Some("timeout".to_owned())),
        // We closed the channel: for a wrong password, or because no password was given.
        ExecOutcome::Stopped => {
            let why = if wrong_password {
                "auth_failed"
            } else {
                "user_cancelled"
            };
            (ActionStatus::Failed, None, Some(why.to_owned()))
        }
    }
}

fn output_bytes(result: &ExecResult) -> u64 {
    result.stdout.total() + result.stderr.total()
}

fn omitted_bytes(result: &ExecResult) -> u64 {
    result.stdout.omitted + result.stderr.omitted
}
