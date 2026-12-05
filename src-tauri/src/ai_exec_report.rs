//! From what the executors report to what the model is told (T137, DESIGN.md
//! 4.9.2). Pure: no I/O, so each mapping has a test.

use serux_agent::actions::{Ran, Rejection};
use serux_agent::tools::{ExecOutcome, StreamEnds};
use serux_console::{Denied, ExecError, ExecReport, Holder, LoginError, SerialError, SerialReport};
use serux_policy::{Approver, Decision, RuleHit, Verdict};
use serux_transport::ssh::Captured;

use crate::terminal::{KeysError, LoginFail, TermError};

#[cfg(test)]
#[path = "ai_exec_report_tests.rs"]
mod tests;

/// One line for the result: the class, the verdict and who let it through.
pub fn decision_line(decision: &Decision, by: Approver, edited: bool) -> String {
    let verdict = match (&decision.verdict, by) {
        (Verdict::Allow, _) => "自动允许",
        (_, Approver::Person) if edited => "用户修改后批准",
        (_, Approver::Person) => "用户批准",
        (_, Approver::ModeSwitch) => "切换模式后放行",
        (Verdict::Ask | Verdict::AskStrong, Approver::Policy) => "自动允许",
        (Verdict::Deny(_), _) => "拒绝",
    };
    let mut line = format!("{}，{verdict}", decision.risk.label());
    if let RuleHit::Allow(id) | RuleHit::Ask(id) | RuleHit::Deny(id) = &decision.hit {
        line.push_str(&format!("（规则 {id}）"));
    }
    line
}

fn ends(c: &Captured) -> StreamEnds {
    StreamEnds {
        head: c.head.clone(),
        tail: c.tail.clone(),
        omitted: c.omitted,
    }
}

fn millis(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The result of a command run on an SSH exec channel.
pub fn ran_from_exec(report: &ExecReport, connection: &str, decision: String) -> Ran {
    let (stdout, stderr) = match &report.result {
        Some(r) => (ends(&r.stdout), ends(&r.stderr)),
        None => (StreamEnds::default(), StreamEnds::default()),
    };
    let mut notes = Vec::new();
    if !report.finish_audited {
        notes.push("命令已执行，但结束记录没有写进审计".to_owned());
    }
    Ran {
        outcome: ExecOutcome {
            action_id: report.action_id.clone(),
            connection: connection.to_owned(),
            status: report.status,
            exit_code: report.exit_code,
            reason: report.reason.clone(),
            stdout,
            stderr,
        },
        duration_ms: millis(report.duration),
        decision,
        notes,
    }
}

/// The result of a command run on a terminal. The terminal has one stream, so
/// all of the output goes under stdout.
pub fn ran_from_serial(report: &SerialReport, connection: &str, decision: String) -> Ran {
    let mut notes = vec![format!(
        "通道：{}",
        match report.channel {
            serux_console::Channel::Serial => "serial",
            serux_console::Channel::Terminal => "terminal",
            serux_console::Channel::Exec => "exec",
        }
    )];
    if report.async_kernel_lines > 0 {
        notes.push(format!(
            "输出里有 {} 行内核异步消息，已标出",
            report.async_kernel_lines
        ));
    }
    if report.release_write_lease {
        notes.push("控制台状态无法确认，写入权已交还用户".to_owned());
    }
    Ran {
        outcome: ExecOutcome {
            action_id: report.action_id.clone(),
            connection: connection.to_owned(),
            status: report.status,
            exit_code: report.exit_code,
            reason: report.reason.clone(),
            stdout: StreamEnds {
                head: report.output.clone().into_bytes(),
                ..StreamEnds::default()
            },
            stderr: StreamEnds::default(),
        },
        duration_ms: millis(report.duration),
        decision,
        notes,
    }
}

/// Why an exec channel run did not start.
pub fn reject_exec(e: &ExecError) -> Rejection {
    match e {
        ExecError::Audit => Rejection::AuditFailed,
        // The audit is written, the link would not take the bytes.
        ExecError::Link(_) => Rejection::ConsoleState("disconnected".to_owned()),
        ExecError::NotText | ExecError::BadNonce => {
            Rejection::SingleLine("命令不是可发送的文本".to_owned())
        }
    }
}

/// Why a login was not tried or typed nothing.
pub fn reject_login(e: &LoginFail) -> Rejection {
    match e {
        LoginFail::NoSession => Rejection::NoSuchConnection,
        LoginFail::Denied(Denied::NotIdle(n)) => Rejection::ConsoleState(n.state.as_str().into()),
        LoginFail::Denied(_) => Rejection::Busy,
        LoginFail::Login(LoginError::NotLoginPrompt(state)) => {
            Rejection::ConsoleState(state.as_str().into())
        }
        LoginFail::Login(LoginError::NoCredential) => Rejection::NoCredential,
        LoginFail::Login(LoginError::UserCancelled) => Rejection::UserCancelled,
        LoginFail::Login(LoginError::Audit) => Rejection::AuditFailed,
        LoginFail::Login(LoginError::Cancelled) => {
            Rejection::RejectedByUser("用户接管了终端".to_owned())
        }
    }
}

/// Why keys were not typed.
pub fn reject_keys(e: &KeysError) -> Rejection {
    match e {
        KeysError::NoSession => Rejection::NoSuchConnection,
        KeysError::Denied(Denied::NotIdle(n)) => Rejection::ConsoleState(n.state.as_str().into()),
        KeysError::Denied(_) => Rejection::Busy,
        KeysError::Exec(e) => reject_exec(e),
    }
}

/// Why a terminal run did not start. When the lease is held by an AI action,
/// the caller may upgrade the returned `Busy` to `BusyOtherChat` if the holder
/// is from another conversation (T174, done in `ai_exec.rs`).
pub fn reject_term(e: &TermError) -> Rejection {
    match e {
        TermError::NoSession => Rejection::NoSuchConnection,
        TermError::Denied(Denied::NotIdle(n)) => Rejection::ConsoleState(n.state.as_str().into()),
        TermError::Denied(Denied::Held(Holder::User)) => Rejection::Busy,
        TermError::Denied(Denied::Held(Holder::AiAction(_))) => Rejection::Busy,
        TermError::Denied(Denied::Held(_)) | TermError::Denied(Denied::UserTyping { .. }) => {
            Rejection::Busy
        }
        TermError::Run(run) => reject_serial(run),
    }
}

/// Upgrade `Busy` to `BusyOtherChat` when the write-lease holder's action
/// belongs to a conversation other than `own_id` (T174, DESIGN.md §3.6.2).
pub fn busy_to_other_chat(
    rejection: Rejection,
    err: &TermError,
    own_id: Option<&str>,
    actions: &dyn ActionLookup,
) -> Rejection {
    if rejection != Rejection::Busy {
        return rejection;
    }
    if let TermError::Denied(Denied::Held(Holder::AiAction(held_action))) = err {
        if let Some(own) = own_id {
            if actions.conversation_of(held_action).as_deref() != Some(own) {
                return Rejection::BusyOtherChat;
            }
        }
    }
    rejection
}

/// Look up the conversation that owns an action. Implemented by the action
/// ledger in `device_session.rs`.
pub trait ActionLookup {
    fn conversation_of(&self, action_id: &str) -> Option<String>;
}

fn reject_serial(e: &SerialError) -> Rejection {
    match e {
        SerialError::NotIdle(n) => Rejection::ConsoleState(n.state.as_str().into()),
        SerialError::Rejected(why) => Rejection::SingleLine(why.to_string()),
        SerialError::BadNonce => Rejection::SingleLine("哨兵无法生成".to_owned()),
        SerialError::Audit => Rejection::AuditFailed,
        SerialError::Cancelled => Rejection::RejectedByUser("用户接管了终端".to_owned()),
    }
}
