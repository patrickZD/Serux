//! An approved command on an SSH exec channel (DESIGN.md 4.4, 4.13, T128, AC-163).
//!
//! The second public way to send for the AI, next to `execute` for a byte link. It
//! takes an `Approved<AiAction>`, writes the audit records first (`authorize`),
//! runs the command, maps what was observed to one of the action states, and
//! writes `action.finished`. An exit code exists only when the server sent one
//! (RL-09).

use std::future::Future;
use std::time::{Duration, Instant};

use serux_policy::{AiAction, Approved};
use serux_transport::ssh::{ExecLimits, ExecOutcome, ExecResult, SshError, SshLink};
use serux_types::frame::Stream;
use serux_types::status::ActionStatus;

use crate::execute::{authorize, ActionLog, ExecError, Finish, SendPlan};

/// Something that can run one command on an exec channel. `SshLink` is the real
/// one; tests use a fake.
pub trait ExecChannel {
    fn exec_with(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
    ) -> impl Future<Output = Result<ExecResult, SshError>> + Send;
}

impl ExecChannel for SshLink {
    fn exec_with(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
    ) -> impl Future<Output = Result<ExecResult, SshError>> + Send {
        SshLink::exec_with(self, command, limits, on_output)
    }
}

/// What came of an action that was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecReport {
    pub action_id: String,
    pub status: ActionStatus,
    /// Set only when the server reported an exit code.
    pub exit_code: Option<i32>,
    /// Why, when the status needs a word: `timeout`, `signal:KILL`,
    /// `channel_open_failed`.
    pub reason: Option<String>,
    /// The head and tail of each stream; `None` when the channel never started.
    pub result: Option<ExecResult>,
    pub duration: Duration,
    /// `false` when `action.finished` could not be written. The command already
    /// ran, so the result is still returned, and the caller raises the alarm.
    pub finish_audited: bool,
}

/// Records `action.approved` and `action.started`, runs `plan.wire` as the command,
/// then records `action.finished`.
///
/// `on_output` gets every chunk as it arrives so the caller can keep the whole
/// output in the session log. On `ExecError::Audit` the command was not started.
pub async fn run_ssh_exec<C: ExecChannel>(
    approved: Approved<AiAction>,
    plan: SendPlan,
    channel: &C,
    log: &dyn ActionLog,
    limits: ExecLimits,
    on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
) -> Result<ExecReport, ExecError> {
    let command = String::from_utf8(plan.wire.clone()).map_err(|_| ExecError::NotText)?;
    let started = authorize(approved, &plan, log)?;
    let begun = Instant::now();
    let ran = channel.exec_with(&command, limits, on_output).await;
    let duration = begun.elapsed();
    let (status, exit_code, reason, result) = match ran {
        Ok(result) => {
            let (status, exit_code, reason) = classify(&result.outcome);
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
fn classify(outcome: &ExecOutcome) -> (ActionStatus, Option<i32>, Option<String>) {
    match outcome {
        ExecOutcome::Exited(0) => (ActionStatus::Succeeded, Some(0), None),
        ExecOutcome::Exited(code) => (ActionStatus::Failed, Some(*code), None),
        ExecOutcome::Signaled(name) => (ActionStatus::Failed, None, Some(format!("signal:{name}"))),
        ExecOutcome::Unknown => (ActionStatus::Unknown, None, None),
        // The remote process may still be running; the caller says so to the model.
        ExecOutcome::TimedOut => (ActionStatus::TimedOut, None, Some("timeout".to_owned())),
    }
}

fn output_bytes(result: &ExecResult) -> u64 {
    result.stdout.total() + result.stderr.total()
}

fn omitted_bytes(result: &ExecResult) -> u64 {
    result.stdout.omitted + result.stderr.omitted
}
