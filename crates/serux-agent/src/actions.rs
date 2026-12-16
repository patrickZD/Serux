//! What the conversation needs to run a command (DESIGN.md 4.9.2, T137).
//!
//! The app implements [`ActionRunner`]: it classifies the command, decides,
//! asks the person, writes the audit record and only then sends. This crate
//! sees none of that: it hands over a validated call and gets back either what
//! happened or the reason nothing was sent. It has no handle to a link or a
//! writer, so it cannot send a byte (RL-01).

use serux_llm::Redactor;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serux_types::status::ActionStatus;

use crate::console_actions::{ConsoleReply, ConsoleRequest};
use crate::tools::{
    exec_output_noted, ExecOutcome, OutputWindow, ReadActionOutput, RunCommand, ToolOutput,
};
use crate::web::BoxFuture;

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
    /// The connection went away between the check and the send.
    NoSuchConnection,
    /// Not the connection this conversation is bound to, or no connection at
    /// all: the two look the same to the model (ADR-0062 B14).
    NotThisConversation,
    Busy,
    /// The write lease is held by an action in another conversation of the same
    /// tab (T174, DESIGN.md §3.6.2).
    BusyOtherChat,
    RollbackRequired,
    /// `wait_for`: the pattern is not a regular expression.
    BadPattern,
    /// `login`: no saved login of this device has that name.
    NoCredential,
    /// `login`: the person cancelled the secure input.
    UserCancelled,
    /// This tool cannot run here now; the word names what is missing.
    Unavailable(String),
    /// The inline chat runs read-only (R0) commands only (DESIGN.md 4.9.17 (c)).
    InlineR0Only,
}

/// Result when the app offers no execution for this turn.
pub const EXEC_UNAVAILABLE: &str = "执行功能当前不可用，命令未发送。";

/// One validated `run_command` call, handed to the app.
#[derive(Debug, Clone)]
pub struct RunRequest {
    /// The model's id of the call; the card of the call is found by it.
    pub call_id: String,
    pub device: String,
    pub call: RunCommand,
    /// Set by stop. The runner must give up waiting for the person and release
    /// the connection soon after it is set (RL-05).
    pub cancel: Arc<AtomicBool>,
}

/// What came of a `run_command` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunReply {
    Ran(Box<Ran>),
    Rejected(Rejection),
}

/// Why a window of saved output could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFail {
    /// Not an action of this conversation (or of this device).
    NoSuchAction,
    OffsetOutOfRange,
    Unavailable,
}

/// The app side of the execution tools. Whatever implements this decides, asks
/// the person, writes the audit record and only then sends (RL-01, RL-02,
/// RL-10); this crate cannot tell which of those happened, only what came back.
pub trait ActionRunner: Send + Sync + 'static {
    /// Runs one command to its end. Calls on one connection arrive one after
    /// the other: the loop does not start the next before this returns.
    fn run<'a>(&'a self, request: RunRequest) -> BoxFuture<'a, RunReply>;
    /// `send_keys`, `wait_for` or `login`, to its end. One after the other on a
    /// connection, like `run`.
    fn console<'a>(&'a self, request: ConsoleRequest) -> BoxFuture<'a, ConsoleReply>;
    /// A window of the saved output of an earlier action. Reads a file, so the
    /// loop calls it on a blocking thread.
    fn read_output(
        &self,
        device: &str,
        call: &ReadActionOutput,
    ) -> Result<OutputWindow, OutputFail>;
}

/// The result of `read_action_output` that did not read anything.
pub fn output_fail_text(fail: OutputFail) -> ToolOutput {
    ToolOutput::error(match fail {
        OutputFail::NoSuchAction => "错误：no_such_action。本对话里没有这个动作。",
        OutputFail::OffsetOutOfRange => "错误：offset_out_of_range。offset 超过了输出的总长度。",
        OutputFail::Unavailable => "错误：读取失败，没有可返回的内容。",
    })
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

/// What to do next for a console state (DESIGN.md 4.6.3). Fixed text, no device
/// content; a state without advice gets nothing.
fn console_state_advice(state: &str) -> &'static str {
    match state {
        "unknown" => "状态 unknown 表示还没收到能识别的输出，可以先用 send_keys 发一个 enter 看提示符，再重试。",
        "boot_log" => "设备在输出启动日志，用 wait_for 等它结束，再重试。",
        "login_prompt" => "设备在等登录，用 login 登录后再重试。",
        "credential_prompt" | "shell_dirty" | "busy" => "请等当前输入或命令结束，或请 FAE 处理后再重试。",
        _ => "",
    }
}

/// The result of a command that was not sent. The wording is fixed; only the
/// detail of the kind is added.
pub fn rejection_output(rejection: &Rejection) -> ToolOutput {
    let text = match rejection {
        Rejection::ConsoleState(state) => {
            let way = console_state_advice(state);
            format!(
                "错误：console_state。控制台当前状态是 {state}，现在不能执行命令，命令未发送。{way}"
            )
        }
        Rejection::Forbidden => "错误：forbidden。这条命令被 Serux 判为禁止，不会发送。".to_owned(),
        Rejection::RuleDenied(rule) => {
            format!("错误：rule_denied。被规则 {rule} 拒绝，命令未发送。")
        }
        Rejection::RejectedByUser(reason) if reason.trim().is_empty() => {
            "错误：rejected_by_user。用户拒绝了这条命令，未给理由，命令未发送。不要再尝试同一条命令或等效命令，改用其他方式解决，或询问用户。".to_owned()
        }
        Rejection::RejectedByUser(reason) => {
            format!("错误：rejected_by_user。用户拒绝了这条命令，理由：{reason}。命令未发送。不要再尝试同一条命令或等效命令，根据用户理由调整方案。")
        }
        Rejection::InlineR0Only => "错误：inline_r0_only。这个对话框只能执行只读（R0）命令，这条命令未发送。需要改动设备的命令请写成建议，转到 AI 对话后再运行。".to_owned(),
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
        // Word for word the read tools' answer (ADR-0062 B14).
        Rejection::NotThisConversation => crate::tools::NOT_THIS_CONVERSATION.to_owned(),
        Rejection::Busy => "错误：busy。这个连接上有动作在执行，命令未发送。".to_owned(),
        Rejection::BusyOtherChat => {
            "错误：busy。这个连接的写入权在本标签的另一个对话手里，命令未发送。".to_owned()
        }
        Rejection::RollbackRequired => {
            "错误：rollback_required。这条命令会改动设备，必须填写 rollback，命令未发送。"
                .to_owned()
        }
        Rejection::BadPattern => "错误：bad_pattern。pattern 不是有效的正则表达式。".to_owned(),
        Rejection::NoCredential => {
            "错误：no_credential。本设备没有这个名字的已保存登录，未发送任何内容。".to_owned()
        }
        Rejection::UserCancelled => {
            "错误：user_cancelled。用户取消了登录，未发送任何内容。".to_owned()
        }
        Rejection::Unavailable(what) => {
            format!("错误：unavailable。{what}当前不可用，未发送任何内容。")
        }
    };
    ToolOutput::error(&text)
}
