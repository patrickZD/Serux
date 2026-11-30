//! Input checks of the execution tools (DESIGN.md 4.9.2, T137). Same rules as
//! the read tools: by hand, every unknown field refused, no value echoed back.

use serde_json::{Map, Value};

use super::args::{connection, only, refuse, without_blank, ArgError};
use super::console_args;
use crate::budget::TOOL_RESULT_MAX_BYTES;

#[cfg(test)]
#[path = "exec_args_tests.rs"]
mod tests;

/// `<EXEC_TIMEOUT_S>` and `<EXEC_TIMEOUT_MAX_S>` (tasks/v0.3/spec.md).
pub const EXEC_TIMEOUT_S: u64 = 30;
pub const EXEC_TIMEOUT_MAX_S: u64 = 600;
/// `<DIRTY_WAIT_S>` (DESIGN.md 4.6.3, AC-165): how long a command waits for a person
/// to finish or clear a half-typed line before it is refused.
pub const DIRTY_WAIT_S: u64 = 60;
/// Longest `purpose`, `expected_effect`, `rollback`, in characters. They only
/// feed the approval card, so a long one is refused rather than cut.
pub const MAX_CARD_TEXT_CHARS: usize = 1000;
/// Longest `action_id`, in characters.
const MAX_ACTION_ID_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunChannel {
    Exec,
    Terminal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCommand {
    pub connection: String,
    pub command: String,
    pub purpose: String,
    pub expected_effect: String,
    pub rollback: Option<String>,
    pub timeout_s: u64,
    pub channel: RunChannel,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadActionOutput {
    pub action_id: String,
    pub offset: u64,
    pub max_bytes: u64,
}

pub use super::console_args::{
    KeysArg, Login, RequestUserAction, SendKeys, WaitArg, WaitFor, KEY_NAMES, MAX_KEYS_TEXT,
    MAX_KEY_SEQUENCE, MAX_QUIET_MS, MAX_WAIT_PATTERN_CHARS,
};

/// A validated call. Built only by [`parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecTool {
    RunCommand(RunCommand),
    ReadActionOutput(ReadActionOutput),
    SendKeys(SendKeys),
    WaitFor(WaitFor),
    Login(Login),
    RequestUserAction(RequestUserAction),
}

pub fn parse(name: &str, input: &Value) -> Result<ExecTool, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    // A blank optional field is not given (`without_blank`). For `send_keys` and
    // `wait_for` the two fields of which exactly one is wanted are both optional
    // here, so the blank one drops out and the filled one is taken.
    match name {
        "run_command" => parse_run(&without_blank(
            fields,
            &["rollback", "timeout_s", "channel"],
        ))
        .map(ExecTool::RunCommand),
        "read_action_output" => parse_read(&without_blank(fields, &["offset", "max_bytes"]))
            .map(ExecTool::ReadActionOutput),
        "send_keys" => console_args::parse_send_keys(&without_blank(fields, &["keys", "text"]))
            .map(ExecTool::SendKeys),
        "wait_for" => console_args::parse_wait_for(&without_blank(
            fields,
            &["pattern", "quiet_ms", "timeout_s"],
        ))
        .map(ExecTool::WaitFor),
        "login" => console_args::parse_login(fields).map(ExecTool::Login),
        "request_user_action" => {
            console_args::parse_request_user_action(fields).map(ExecTool::RequestUserAction)
        }
        _ => Err(ArgError("参数无效：没有这个工具".to_owned())),
    }
}

/// A string of 1 to `max` characters, not blank, with no control characters
/// other than line breaks and tabs (a NUL never reaches the policy or a wire).
pub(super) fn check_text(field: &str, value: &str, max: usize) -> Result<String, ArgError> {
    let bad = value.trim().is_empty()
        || value.chars().count() > max
        || value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
    if bad {
        return Err(refuse(
            field,
            &format!("不能为空，不超过 {max} 个字符，不含控制字符"),
        ));
    }
    Ok(value.to_owned())
}

pub(super) fn text(
    fields: &Map<String, Value>,
    field: &str,
    max: usize,
) -> Result<String, ArgError> {
    let value = fields
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| refuse(field, "必填，字符串"))?;
    check_text(field, value, max)
}

fn parse_run(fields: &Map<String, Value>) -> Result<RunCommand, ArgError> {
    const ALLOWED: [&str; 7] = [
        "connection",
        "command",
        "purpose",
        "expected_effect",
        "rollback",
        "timeout_s",
        "channel",
    ];
    only(fields, &ALLOWED)?;
    let rollback = rollback(fields)?;
    Ok(RunCommand {
        connection: connection(fields)?,
        // Judged and sent as it is; line breaks are the policy's business
        // (DESIGN.md 4.8.2), so the length is not limited here.
        command: text(fields, "command", usize::MAX)?,
        purpose: text(fields, "purpose", MAX_CARD_TEXT_CHARS)?,
        expected_effect: text(fields, "expected_effect", MAX_CARD_TEXT_CHARS)?,
        rollback,
        timeout_s: timeout(fields)?,
        channel: channel(fields)?,
    })
}

/// `rollback` is optional. Models that fill every field send `""` or `null` when
/// there is nothing to undo, so a blank value is taken as not given; whether an
/// R2 command needs one is checked after classification (`rollback_required`,
/// DESIGN.md 4.9.2). Text that is given is checked like the other card fields.
fn rollback(fields: &Map<String, Value>) -> Result<Option<String>, ArgError> {
    match fields.get("rollback") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => check_text("rollback", s, MAX_CARD_TEXT_CHARS).map(Some),
        Some(_) => Err(refuse("rollback", "必须是字符串")),
    }
}

pub(super) fn timeout(fields: &Map<String, Value>) -> Result<u64, ArgError> {
    let Some(value) = fields.get("timeout_s") else {
        return Ok(EXEC_TIMEOUT_S);
    };
    value
        .as_u64()
        .filter(|n| (1..=EXEC_TIMEOUT_MAX_S).contains(n))
        .ok_or_else(|| {
            refuse(
                "timeout_s",
                &format!("必须是 1 到 {EXEC_TIMEOUT_MAX_S} 的整数"),
            )
        })
}

fn channel(fields: &Map<String, Value>) -> Result<RunChannel, ArgError> {
    match fields.get("channel").map(Value::as_str) {
        None | Some(Some("exec")) => Ok(RunChannel::Exec),
        Some(Some("terminal")) => Ok(RunChannel::Terminal),
        Some(_) => Err(refuse("channel", "只能是 exec 或 terminal")),
    }
}

fn parse_read(fields: &Map<String, Value>) -> Result<ReadActionOutput, ArgError> {
    only(fields, &["action_id", "offset", "max_bytes"])?;
    let offset = match fields.get("offset") {
        None => 0,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| refuse("offset", "必须是不小于 0 的整数"))?,
    };
    let max_bytes = match fields.get("max_bytes") {
        None => TOOL_RESULT_MAX_BYTES,
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=TOOL_RESULT_MAX_BYTES).contains(n))
            .ok_or_else(|| {
                refuse(
                    "max_bytes",
                    &format!("必须是 1 到 {TOOL_RESULT_MAX_BYTES} 的整数"),
                )
            })?,
    };
    Ok(ReadActionOutput {
        action_id: text(fields, "action_id", MAX_ACTION_ID_CHARS)?,
        offset,
        max_bytes,
    })
}
