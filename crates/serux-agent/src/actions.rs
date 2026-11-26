//! What the conversation needs to run a command (DESIGN.md 4.9.2, T137).
//!
//! The app implements [`ActionRunner`]: it classifies the command, decides,
//! asks the person, writes the audit record and only then sends. This crate
//! sees none of that: it hands over a validated call and gets back either what
//! happened or the reason nothing was sent. It has no handle to a link or a
//! writer, so it cannot send a byte (RL-01).

use serux_llm::Redactor;

use serux_types::status::ActionStatus;

use crate::tools::{exec_output_noted, ExecOutcome, ToolOutput};

#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;

/// A command that was sent and ended, or at least was observed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub outcome: ExecOutcome,
    pub duration_ms: u64,
    /// Risk class, verdict and the rule that decided, as one line.
    pub decision: String,
    /// What Serux observed besides the output (async kernel lines, a fill).
    pub notes: Vec<String>,
}

/// Why nothing was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rejection {
    ConsoleState(String),
    Forbidden,
    RuleDenied(String),
    RejectedByUser(String),
    ObserveMode,
    SingleLine(String),
    AuditFailed,
    NoSuchConnection,
    Busy,
    RollbackRequired,
}

/// The result of a command for the model. The output is device text and goes
/// through the same redact, escape, cut, wrap steps as every other result.
pub fn ran_output(ran: &Ran, redactor: &dyn Redactor, max: u64) -> ToolOutput {
    let mut outcome = ran.outcome.clone();
    // RL-09: an end signal without an exit code is not a success.
    if outcome.status == ActionStatus::Succeeded && outcome.exit_code.is_none() {
        outcome.status = ActionStatus::Unknown;
    }
    let mut extra = format!("耗时：{} ms\n判定：{}\n", ran.duration_ms, ran.decision);
    for note in &ran.notes {
        extra.push_str(&format!("说明：{note}\n"));
    }
    exec_output_noted(&outcome, &extra, redactor, max)
}

/// The result of a command that was not sent. The wording is fixed; only the
/// detail of the kind is added.
pub fn rejection_output(rejection: &Rejection) -> ToolOutput {
    let text = match rejection {
        Rejection::ConsoleState(state) => {
            format!("错误：console_state。控制台当前状态是 {state}，现在不能执行命令，命令未发送。")
        }
        Rejection::Forbidden => "错误：forbidden。这条命令被 Serux 判为禁止，不会发送。".to_owned(),
        Rejection::RuleDenied(rule) => {
            format!("错误：rule_denied。被规则 {rule} 拒绝，命令未发送。")
        }
        Rejection::RejectedByUser(reason) if reason.trim().is_empty() => {
            "错误：rejected_by_user。用户拒绝了这条命令，未给理由，命令未发送。".to_owned()
        }
        Rejection::RejectedByUser(reason) => {
            format!("错误：rejected_by_user。用户拒绝了这条命令，理由：{reason}。命令未发送。")
        }
        Rejection::ObserveMode => {
            "错误：observe_mode。当前是观察模式，不能执行命令，命令未发送。".to_owned()
        }
        Rejection::SingleLine(item) => {
            format!("错误：single_line。命令不符合单行要求（{item}），命令未发送。")
        }
        Rejection::AuditFailed => "错误：audit_failed。审计记录写不进去，命令未发送。".to_owned(),
        Rejection::NoSuchConnection => {
            "错误：no_such_connection。没有这个连接，命令未发送。".to_owned()
        }
        Rejection::Busy => "错误：busy。这个连接上有动作在执行，命令未发送。".to_owned(),
        Rejection::RollbackRequired => {
            "错误：rollback_required。这条命令会改动设备，必须填写 rollback，命令未发送。"
                .to_owned()
        }
    };
    ToolOutput::error(&text)
}
