use std::time::Duration;

use serux_agent::actions::Rejection;
use serux_console::{
    Channel, ConsoleState, Denied, ExecError, ExecReport, Holder, LoginError, NotIdle, SerialError,
    SerialReport,
};
use serux_policy::{decide, Approver, ConsoleAccepts, Context, Source, LINUX_SHELL};
use serux_transport::ssh::{Captured, ExecOutcome as WireOutcome, ExecResult};
use serux_types::permission::Mode;
use serux_types::status::ActionStatus;

use super::*;

fn decision(command: &str) -> Decision {
    let ctx = Context {
        mode: Mode::Ask,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    decide(command, Source::Ai, &ctx)
}

#[test]
fn the_decision_line_says_the_class_and_who_let_it_through() {
    let d = decision("uname -a");
    assert_eq!(decision_line(&d, Approver::Policy, false), "R0，自动允许");
    let d = decision("reboot");
    assert_eq!(decision_line(&d, Approver::Person, false), "R2，用户批准");
    assert_eq!(
        decision_line(&d, Approver::Person, true),
        "R2，用户修改后批准"
    );
}

#[test]
fn a_serial_result_names_the_channel_and_marks_kernel_lines() {
    let report = SerialReport {
        action_id: "act-1".into(),
        channel: Channel::Terminal,
        status: ActionStatus::Succeeded,
        exit_code: Some(0),
        reason: None,
        output: "hello\n".into(),
        async_kernel_lines: 2,
        duration: Duration::from_millis(40),
        finish_audited: true,
        release_write_lease: false,
    };
    let ran = ran_from_serial(&report, "ssh:lab", "R0，自动允许".into());
    assert_eq!(ran.outcome.exit_code, Some(0));
    assert_eq!(ran.outcome.stdout.head, b"hello\n");
    assert_eq!(ran.duration_ms, 40);
    assert!(ran.notes.iter().any(|n| n.contains("terminal")));
    assert!(ran.notes.iter().any(|n| n.contains("2 行")));
}

#[test]
fn an_exec_result_keeps_both_streams_and_never_invents_an_exit_code() {
    let captured = |text: &str| Captured {
        head: text.as_bytes().to_vec(),
        tail: Vec::new(),
        omitted: 0,
    };
    let report = ExecReport {
        action_id: "act-2".into(),
        status: ActionStatus::TimedOut,
        exit_code: None,
        reason: Some("timeout".into()),
        result: Some(ExecResult {
            stdout: captured("out"),
            stderr: captured("err"),
            outcome: WireOutcome::TimedOut,
        }),
        duration: Duration::from_secs(2),
        finish_audited: false,
    };
    let ran = ran_from_exec(&report, "ssh:lab", "R1，自动允许".into());
    assert_eq!(ran.outcome.exit_code, None);
    assert_eq!(ran.outcome.stdout.head, b"out");
    assert_eq!(ran.outcome.stderr.head, b"err");
    assert_eq!(ran.duration_ms, 2000);
    assert!(ran.notes.iter().any(|n| n.contains("审计")));
}

#[test]
fn every_executor_refusal_has_a_named_kind() {
    assert_eq!(reject_exec(&ExecError::Audit), Rejection::AuditFailed);
    let not_idle = NotIdle {
        state: ConsoleState::LoginPrompt,
    };
    assert_eq!(
        reject_term(&TermError::Denied(Denied::NotIdle(not_idle))),
        Rejection::ConsoleState("login_prompt".into())
    );
    assert_eq!(
        reject_term(&TermError::Denied(Denied::Held(Holder::User))),
        Rejection::Busy
    );
    assert_eq!(
        reject_term(&TermError::Denied(Denied::UserTyping { retry_in_ms: 5 })),
        Rejection::Busy
    );
    assert_eq!(
        reject_term(&TermError::Run(SerialError::Audit)),
        Rejection::AuditFailed
    );
    assert_eq!(
        reject_term(&TermError::NoSession),
        Rejection::NoSuchConnection
    );
    for (error, want) in [
        (LoginError::NoCredential, Rejection::NoCredential),
        (LoginError::UserCancelled, Rejection::UserCancelled),
        (LoginError::Audit, Rejection::AuditFailed),
        (
            LoginError::NotLoginPrompt(ConsoleState::ShellIdle),
            Rejection::ConsoleState("shell_idle".into()),
        ),
    ] {
        assert_eq!(reject_login(&LoginFail::Login(error)), want);
    }
    assert_eq!(
        reject_login(&LoginFail::NoSession),
        Rejection::NoSuchConnection
    );
    assert_eq!(
        reject_login(&LoginFail::Denied(Denied::Held(Holder::User))),
        Rejection::Busy
    );
    assert_eq!(
        reject_keys(&KeysError::NoSession),
        Rejection::NoSuchConnection
    );
    assert_eq!(
        reject_keys(&KeysError::Denied(Denied::Held(Holder::User))),
        Rejection::Busy
    );
    assert_eq!(
        reject_keys(&KeysError::Exec(ExecError::Audit)),
        Rejection::AuditFailed
    );
    assert!(matches!(
        reject_term(&TermError::Run(SerialError::Cancelled)),
        Rejection::RejectedByUser(_)
    ));
}

// -- T174: busy_to_other_chat -----------------------------------------------

/// A stub that always says the action belongs to conversation "conv-A".
struct FixedLookup;
impl ActionLookup for FixedLookup {
    fn conversation_of(&self, _action_id: &str) -> Option<String> {
        Some("conv-A".to_owned())
    }
}

#[test]
fn multi_chat_lease_busy_becomes_other_chat_when_different_conversation() {
    let err = TermError::Denied(Denied::Held(Holder::AiAction("act-1".into())));
    let r = reject_term(&err);
    assert_eq!(r, Rejection::Busy);
    // The caller is "conv-B", the holder (via FixedLookup) is "conv-A".
    let upgraded = busy_to_other_chat(r, &err, Some("conv-B"), &FixedLookup);
    assert_eq!(upgraded, Rejection::BusyOtherChat);
}

#[test]
fn multi_chat_lease_busy_stays_when_same_conversation() {
    let err = TermError::Denied(Denied::Held(Holder::AiAction("act-1".into())));
    let r = reject_term(&err);
    // The caller is "conv-A", the holder (via FixedLookup) is also "conv-A".
    let kept = busy_to_other_chat(r, &err, Some("conv-A"), &FixedLookup);
    assert_eq!(kept, Rejection::Busy);
}

#[test]
fn multi_chat_lease_busy_stays_when_no_own_conversation() {
    let err = TermError::Denied(Denied::Held(Holder::AiAction("act-1".into())));
    let r = reject_term(&err);
    // No own conversation (general conversation).
    let kept = busy_to_other_chat(r, &err, None, &FixedLookup);
    assert_eq!(kept, Rejection::Busy);
}

#[test]
fn multi_chat_lease_busy_stays_when_holder_is_user() {
    let err = TermError::Denied(Denied::Held(Holder::User));
    let r = reject_term(&err);
    let kept = busy_to_other_chat(r, &err, Some("conv-B"), &FixedLookup);
    assert_eq!(kept, Rejection::Busy);
}
