//! Tests of an approved command run on an SSH exec channel (T128, AC-163, AC-172,
//! RL-09, RL-10). The channel is a fake that plays a script, so these tests
//! cover the audit order, the status mapping and the output hand-over.
//! The real SSH server is used by the application's `exec_e2e` test.

use std::sync::Mutex;
use std::time::Duration;

use serux_policy::{
    AiAction, ApprovalBook, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::ssh::{Captured, ExecLimits, ExecOutcome, ExecResult, SshError};
use serux_types::event::EventType;
use serux_types::frame::Stream;
use serux_types::permission::Mode;
use serux_types::status::ActionStatus;

use crate::{
    run_ssh_exec, ActionEvent, ActionLog, AuditFailure, Channel, ExecChannel, ExecError, SendPlan,
};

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
        let events = self.events.lock().unwrap();
        events.iter().map(|e| e.event_type).collect()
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

/// Plays one scripted run and counts the commands it was asked to start.
struct FakeChannel {
    chunks: Vec<(Stream, &'static [u8])>,
    result: Result<ExecOutcome, SshError>,
    started: Mutex<Vec<String>>,
}

impl FakeChannel {
    fn new(outcome: ExecOutcome) -> Self {
        Self {
            chunks: vec![(Stream::Stdout, b"hello\n"), (Stream::Stderr, b"warn\n")],
            result: Ok(outcome),
            started: Mutex::new(Vec::new()),
        }
    }

    fn refusing() -> Self {
        Self {
            chunks: Vec::new(),
            result: Err(SshError::Disconnected),
            started: Mutex::new(Vec::new()),
        }
    }
}

impl ExecChannel for FakeChannel {
    async fn exec_with(
        &self,
        command: &str,
        _limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
    ) -> Result<ExecResult, SshError> {
        self.started.lock().unwrap().push(command.to_owned());
        let outcome = self.result.clone()?;
        let (mut out, mut err) = (Captured::default(), Captured::default());
        for (stream, bytes) in &self.chunks {
            on_output(*stream, bytes);
            let kept = if *stream == Stream::Stdout {
                &mut out
            } else {
                &mut err
            };
            kept.head.extend_from_slice(bytes);
        }
        Ok(ExecResult {
            stdout: out,
            stderr: err,
            outcome,
        })
    }
}

fn approved(command: &str) -> serux_policy::Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".to_owned(),
        connection: "ssh:thor".to_owned(),
        command: command.to_owned(),
    };
    match ApprovalBook::default()
        .submit(action, Source::Ai, &ctx, Nonce::from_random([3; 16]))
        .expect("submit")
        .1
    {
        Outcome::Approved(a) => a,
        other => panic!("{command}: wanted approved, got {other:?}"),
    }
}

fn plan(command: &str) -> SendPlan {
    SendPlan {
        channel: Channel::Exec,
        wire: command.as_bytes().to_vec(),
        sent_text: command.to_owned(),
        write_owner: "ai".to_owned(),
    }
}

fn limits() -> ExecLimits {
    ExecLimits {
        timeout: Duration::from_secs(5),
        max_output: 1024,
    }
}

async fn run(
    channel: &FakeChannel,
    log: &FakeLog,
) -> (Result<crate::ExecReport, ExecError>, Vec<(Stream, Vec<u8>)>) {
    let mut got = Vec::new();
    let report = run_ssh_exec(
        approved("ls"),
        plan("ls"),
        channel,
        log,
        limits(),
        &mut |stream, bytes| got.push((stream, bytes.to_vec())),
    )
    .await;
    (report, got)
}

#[tokio::test]
async fn ssh_exec_events_are_approved_started_finished_and_output_is_handed_over() {
    let channel = FakeChannel::new(ExecOutcome::Exited(0));
    let log = FakeLog::new(None);
    let (report, got) = run(&channel, &log).await;
    let report = report.expect("report");
    assert_eq!(
        log.types(),
        vec![
            EventType::ActionApproved,
            EventType::ActionStarted,
            EventType::ActionFinished
        ]
    );
    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(report.exit_code, Some(0));
    assert_eq!(
        got,
        vec![
            (Stream::Stdout, b"hello\n".to_vec()),
            (Stream::Stderr, b"warn\n".to_vec())
        ]
    );
    let events = log.events.lock().unwrap();
    assert_eq!(events[2].payload["status"], "succeeded");
    assert_eq!(events[2].payload["output_bytes"], 11);
}

#[tokio::test]
async fn ssh_exec_audit_failure_before_the_start_runs_nothing() {
    for fail_at in [1, 2] {
        let channel = FakeChannel::new(ExecOutcome::Exited(0));
        let log = FakeLog::new(Some(fail_at));
        let (report, got) = run(&channel, &log).await;
        assert!(matches!(report, Err(ExecError::Audit)));
        assert!(channel.started.lock().unwrap().is_empty());
        assert!(got.is_empty());
    }
}

#[tokio::test]
async fn ssh_exec_outcomes_map_to_the_observed_states() {
    let cases = [
        (ExecOutcome::Exited(0), ActionStatus::Succeeded, Some(0)),
        (ExecOutcome::Exited(1), ActionStatus::Failed, Some(1)),
        (ExecOutcome::Exited(127), ActionStatus::Failed, Some(127)),
        (
            ExecOutcome::Signaled("KILL".to_owned()),
            ActionStatus::Failed,
            None,
        ),
        (ExecOutcome::Unknown, ActionStatus::Unknown, None),
        (ExecOutcome::TimedOut, ActionStatus::TimedOut, None),
    ];
    for (outcome, status, code) in cases {
        let channel = FakeChannel::new(outcome.clone());
        let log = FakeLog::new(None);
        let report = run(&channel, &log).await.0.expect("report");
        assert_eq!(report.status, status, "{outcome:?}");
        assert_eq!(report.exit_code, code, "{outcome:?}");
    }
}

#[tokio::test]
async fn ssh_exec_a_timeout_says_the_remote_may_still_run() {
    let channel = FakeChannel::new(ExecOutcome::TimedOut);
    let log = FakeLog::new(None);
    let report = run(&channel, &log).await.0.expect("report");
    assert_eq!(report.reason.as_deref(), Some("timeout"));
    let events = log.events.lock().unwrap();
    assert_eq!(events[2].payload["reason"], "timeout");
}

#[tokio::test]
async fn ssh_exec_a_channel_that_cannot_start_is_failed_and_still_closed_in_the_audit() {
    let channel = FakeChannel::refusing();
    let log = FakeLog::new(None);
    let report = run(&channel, &log).await.0.expect("report");
    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("channel_open_failed"));
    assert!(report.result.is_none());
    assert_eq!(log.types().last(), Some(&EventType::ActionFinished));
}

#[tokio::test]
async fn ssh_exec_a_finish_that_cannot_be_recorded_is_reported_not_hidden() {
    let channel = FakeChannel::new(ExecOutcome::Exited(0));
    let log = FakeLog::new(Some(3));
    let report = run(&channel, &log)
        .await
        .0
        .expect("the command already ran");
    assert!(!report.finish_audited);
    assert_eq!(report.status, ActionStatus::Succeeded);
}
