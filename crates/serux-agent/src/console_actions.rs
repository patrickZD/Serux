//! `send_keys`, `wait_for` and `login`: what the loop hands to the app and the
//! results it gets back (DESIGN.md 4.9.2, T138).
//!
//! Like `run_command` they go through [`ActionRunner`](crate::actions::ActionRunner):
//! this crate sees no link and no writer (RL-01), only a validated call out and
//! a plain result in.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serux_llm::Redactor;
use serux_types::status::ActionStatus;

use crate::actions::{rejection_output, Rejection};
use crate::tools::{wait_output, Login, SendKeys, ToolOutput, WaitFor};

#[cfg(test)]
#[path = "console_actions_tests.rs"]
mod tests;

pub use crate::tools::WaitOutcome;

/// One validated call of the three tools.
#[derive(Debug, Clone)]
pub enum ConsoleCall {
    SendKeys(SendKeys),
    WaitFor(WaitFor),
    Login(Login),
}

/// A call handed to the app.
#[derive(Debug, Clone)]
pub struct ConsoleRequest {
    pub call_id: String,
    pub device: String,
    pub call: ConsoleCall,
    /// Set by stop; the runner gives up waiting and lets go of the connection
    /// soon after (RL-05).
    pub cancel: Arc<AtomicBool>,
}

/// Keys that were typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysDone {
    pub action_id: String,
    pub status: ActionStatus,
    /// The console state after the keys, a name of DESIGN.md 4.6.3.
    pub state_after: String,
    /// Risk class and who let it through, as one line.
    pub decision: String,
}

/// A login that ran to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedIn {
    pub action_id: String,
    pub status: ActionStatus,
    pub state_after: String,
    /// `auth_failed`, `timeout`, `link_closed`, `taken_over`, `no_password_prompt`.
    pub reason: Option<String>,
    pub decision: String,
}

/// What came of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleReply {
    Keys(KeysDone),
    Waited(WaitOutcome),
    LoggedIn(LoggedIn),
    Rejected(Rejection),
}

/// The result for the model. Only `wait_for` carries device text, and it goes
/// through the same redact, escape, cut, wrap steps as every other result.
pub fn console_output(reply: &ConsoleReply, redactor: &dyn Redactor, max: u64) -> ToolOutput {
    match reply {
        ConsoleReply::Keys(k) => keys_output(k),
        ConsoleReply::Waited(w) => wait_output(w, redactor, max),
        ConsoleReply::LoggedIn(l) => login_output(l),
        ConsoleReply::Rejected(why) => rejection_output(why),
    }
}

fn keys_output(k: &KeysDone) -> ToolOutput {
    let text = format!(
        "动作：{}\n状态：{}\n控制台现在的状态：{}\n判定：{}\n",
        k.action_id,
        k.status.as_str(),
        k.state_after,
        k.decision
    );
    ok(text, format!("{}，{}", k.status.as_str(), k.state_after))
}

fn login_output(l: &LoggedIn) -> ToolOutput {
    // A wrong password is an error of the call, and says nothing else about it.
    if l.reason.as_deref() == Some("auth_failed") {
        let text = format!(
            "错误：auth_failed。登录没有成功，控制台现在的状态：{}。不要重试同一个凭据引用，请用户检查密码。",
            l.state_after
        );
        return ToolOutput::error(&text);
    }
    let mut text = format!(
        "动作：{}\n状态：{}\n控制台现在的状态：{}\n判定：{}\n",
        l.action_id,
        l.status.as_str(),
        l.state_after,
        l.decision
    );
    if let Some(reason) = &l.reason {
        text.push_str(&format!("原因：{reason}\n"));
    }
    ok(text, format!("{}，{}", l.status.as_str(), l.state_after))
}

fn ok(text: String, summary: String) -> ToolOutput {
    ToolOutput {
        text,
        is_error: false,
        summary,
        truncated_bytes: 0,
    }
}
