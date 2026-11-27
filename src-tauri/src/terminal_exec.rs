//! An approved AI command on a terminal: a serial port, or the PTY shell of an
//! SSH connection (T137, DESIGN.md 4.7, 4.6.3).
//!
//! A child of `terminal` so it reaches the session's private parts. It takes
//! the write lease, starts the fold of the sentinel wrapping, runs the command
//! and lets both go again, whatever happens, including when the future is
//! dropped by a stop (RL-05).

use std::sync::Arc;
use std::time::Duration;

use serux_console::{
    run_serial, ActionLog, Channel as WireChannel, Denied, SerialError, SerialReport, SerialRun,
};
use serux_policy::{AiAction, Approved};

use super::{LeaseError, Session, Sessions};

/// `<INTERRUPT_GRACE_MS>` (tasks/v0.3/spec.md).
const INTERRUPT_GRACE: Duration = Duration::from_millis(2000);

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

impl Sessions {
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
        let folding = session.begin_fold(run.command, run.nonce);
        let _cleanup = Cleanup {
            sessions: self,
            session: Arc::clone(&session),
            id: run.id,
            action_id,
            folding,
        };
        let profile = session.profile.clone();
        run_serial(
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
            },
        )
        .await
        .map_err(TermError::Run)
    }
}
