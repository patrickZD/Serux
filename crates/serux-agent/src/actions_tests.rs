use serux_llm::{RedactError, Redactor};
use serux_types::status::ActionStatus;

use super::{ran_output, rejection_output, Ran, Rejection};
use crate::tools::{ExecOutcome, StreamEnds};

/// Replaces the word `SECRET`; fails on `BOOM`.
struct Fake;

impl Redactor for Fake {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        if raw.contains("BOOM") {
            return Err(RedactError("scripted".into()));
        }
        Ok(raw.replace("SECRET", "[已脱敏]"))
    }
}

fn ran(status: ActionStatus, code: Option<i32>) -> Ran {
    Ran {
        outcome: ExecOutcome {
            action_id: "act-1".into(),
            connection: "ssh:thor".into(),
            status,
            exit_code: code,
            reason: None,
            stdout: StreamEnds {
                head: b"hello\n".to_vec(),
                ..StreamEnds::default()
            },
            stderr: StreamEnds::default(),
        },
        duration_ms: 1200,
        decision: "R1，允许（规则 allow-uname）".into(),
        notes: vec!["串口日志有异步内核输出 2 行".into()],
    }
}

#[test]
fn a_ran_command_reports_status_duration_decision_and_notes() {
    let out = ran_output(&ran(ActionStatus::Succeeded, Some(0)), &Fake, 16 * 1024);
    assert!(!out.is_error);
    assert!(out.text.contains("状态：succeeded，退出码：0"));
    assert!(out.text.contains("耗时：1200 ms"));
    assert!(out.text.contains("判定：R1，允许（规则 allow-uname）"));
    assert!(out.text.contains("串口日志有异步内核输出 2 行"));
    assert!(out.text.contains("hello"));
}

#[test]
fn success_without_an_exit_code_is_never_reported_as_succeeded() {
    // RL-09: no exit code is not a zero.
    let out = ran_output(&ran(ActionStatus::Succeeded, None), &Fake, 16 * 1024);
    assert!(!out.text.contains("状态：succeeded"));
    assert!(out.text.contains("状态：unknown"));
}

#[test]
fn the_notes_stay_inside_the_budget() {
    let out = ran_output(&ran(ActionStatus::Succeeded, Some(0)), &Fake, 400);
    assert!(out.text.len() <= 400, "{} bytes", out.text.len());
}

#[test]
fn a_failing_redactor_returns_no_command_output() {
    let mut r = ran(ActionStatus::Succeeded, Some(0));
    r.outcome.stdout.head = b"BOOM".to_vec();
    let out = ran_output(&r, &Fake, 16 * 1024);
    assert!(out.is_error && !out.text.contains("BOOM"));
}

#[test]
fn every_rejection_is_an_error_named_by_its_kind() {
    let cases = [
        (
            Rejection::ConsoleState("login_prompt".into()),
            "console_state",
        ),
        (Rejection::Forbidden, "forbidden"),
        (Rejection::RuleDenied("no-reboot".into()), "rule_denied"),
        (
            Rejection::RejectedByUser("not now".into()),
            "rejected_by_user",
        ),
        (Rejection::ObserveMode, "observe_mode"),
        (Rejection::SingleLine("含换行".into()), "single_line"),
        (Rejection::AuditFailed, "audit_failed"),
        (Rejection::NoSuchConnection, "no_such_connection"),
        (Rejection::Busy, "busy"),
        (Rejection::RollbackRequired, "rollback_required"),
        (Rejection::InlineR0Only, "inline_r0_only"),
    ];
    for (rejection, kind) in cases {
        let out = rejection_output(&rejection);
        assert!(out.is_error, "{kind}");
        assert!(
            out.text.starts_with(&format!("错误：{kind}")),
            "{kind}: {}",
            out.text
        );
    }
}

// ADR-0062 B14: an execution tool on a connection outside the conversation
// answers with the read tools' sentence, so the model cannot tell a connection
// that exists elsewhere from one that does not.
#[test]
fn a_connection_outside_the_conversation_gets_the_read_tools_sentence() {
    let out = rejection_output(&Rejection::NotThisConversation);
    assert!(out.is_error);
    assert_eq!(out.text, crate::tools::NOT_THIS_CONVERSATION);
    assert_eq!(out.summary, out.text);
}

// Maintainer 2026-11-30: "unknown" alone left the model with no way forward.
#[test]
fn a_console_state_refusal_names_the_way_forward_for_each_state() {
    let cases = [
        ("unknown", "send_keys", "enter"),
        ("boot_log", "wait_for", "启动日志"),
        ("login_prompt", "login", "login"),
        ("credential_prompt", "等", "FAE"),
        ("shell_dirty", "等", "FAE"),
        ("busy", "等", "FAE"),
    ];
    for (state, a, b) in cases {
        let out = rejection_output(&Rejection::ConsoleState(state.into()));
        assert!(out.text.contains(state), "{state}: {}", out.text);
        assert!(
            out.text.contains(a) && out.text.contains(b),
            "{state}: {}",
            out.text
        );
        assert!(out.text.contains("命令未发送"), "{state}");
    }
    // A state with no advice keeps the plain refusal.
    let out = rejection_output(&Rejection::ConsoleState("disconnected".into()));
    assert!(out.text.ends_with("命令未发送。"), "{}", out.text);
}

#[test]
fn a_rejection_carries_only_its_detail() {
    let out = rejection_output(&Rejection::ConsoleState("login_prompt".into()));
    assert!(out.text.contains("login_prompt"));
    let out = rejection_output(&Rejection::RejectedByUser("not now".into()));
    assert!(out.text.contains("not now"));
    let out = rejection_output(&Rejection::RejectedByUser(String::new()));
    assert!(out.text.contains("未给理由"));
    // The refusal of a forbidden command says it was not sent, and nothing else.
    let out = rejection_output(&Rejection::Forbidden);
    assert!(out.text.contains("不会发送"));
    let out = rejection_output(&Rejection::AuditFailed);
    assert!(out.text.contains("未发送"));
}
