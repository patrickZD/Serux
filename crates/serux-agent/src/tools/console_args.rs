//! Input checks of `send_keys`, `wait_for`, `login` and `request_user_action`
//! (DESIGN.md 4.9.2, T138). Same rules as the other tools: by hand, every
//! unknown field refused, no value echoed back.

use serde_json::{Map, Value};

use super::args::{connection, only, refuse, ArgError};
use super::exec_args::{check_text, text, timeout, EXEC_TIMEOUT_S, MAX_CARD_TEXT_CHARS};

/// `<MAX_KEYS_TEXT>` (tasks/v0.3/spec.md): text one `send_keys` types.
pub const MAX_KEYS_TEXT: usize = 256;
/// Most keys in one `keys` list.
pub const MAX_KEY_SEQUENCE: usize = 32;
/// Longest `wait_for` pattern, in characters (DESIGN.md 4.9.2).
pub const MAX_WAIT_PATTERN_CHARS: usize = 256;
/// Longest quiet time `wait_for` may ask for, in milliseconds.
pub const MAX_QUIET_MS: u64 = 60_000;
/// Longest `credential_ref`, in characters.
const MAX_CREDENTIAL_REF_CHARS: usize = 128;

/// The keys the model may name. The policy crate gives each its bytes and its
/// level; a test in the app checks that every name here is one it knows.
pub const KEY_NAMES: [&str; 20] = [
    "enter", "ctrl_c", "esc", "q", "up", "down", "left", "right", "f1", "f2", "f3", "f4", "f5",
    "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

/// What `send_keys` types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeysArg {
    /// Key names, in order.
    Named(Vec<String>),
    /// Literal text.
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendKeys {
    pub connection: String,
    pub purpose: String,
    pub input: KeysArg,
}

/// What `wait_for` waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitArg {
    Pattern(String),
    QuietMs(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitFor {
    pub connection: String,
    pub what: WaitArg,
    pub timeout_s: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Login {
    pub connection: String,
    /// The name of a saved credential, never the secret.
    pub credential_ref: Option<String>,
    /// Inline username provided by the user (ADR-0068).
    pub username: Option<String>,
    /// Inline password provided by the user (ADR-0068). Redacted from history
    /// after the call.
    pub password: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestUserAction {
    pub instruction: String,
    pub expected_observation: String,
}

pub fn parse_send_keys(fields: &Map<String, Value>) -> Result<SendKeys, ArgError> {
    only(fields, &["connection", "purpose", "keys", "text"])?;
    let input = match (fields.get("keys"), fields.get("text")) {
        (Some(keys), None) => KeysArg::Named(key_names(keys)?),
        (None, Some(text)) => KeysArg::Text(key_text(text)?),
        _ => return Err(refuse("keys", "keys 和 text 必须给出且只能给出一个")),
    };
    Ok(SendKeys {
        connection: connection(fields)?,
        purpose: text(fields, "purpose", MAX_CARD_TEXT_CHARS)?,
        input,
    })
}

fn key_names(value: &Value) -> Result<Vec<String>, ArgError> {
    let bad = || {
        refuse(
            "keys",
            &format!("必须是 1 到 {MAX_KEY_SEQUENCE} 个按键名的数组"),
        )
    };
    let list = value.as_array().ok_or_else(bad)?;
    if list.is_empty() || list.len() > MAX_KEY_SEQUENCE {
        return Err(bad());
    }
    list.iter()
        .map(|v| {
            v.as_str()
                .filter(|n| KEY_NAMES.contains(n))
                .map(str::to_owned)
                .ok_or_else(|| refuse("keys", "有不认识的按键名"))
        })
        .collect()
}

/// Control characters are the policy's to judge (it knows which ones to refuse),
/// so only the size is checked here.
fn key_text(value: &Value) -> Result<String, ArgError> {
    let text = value
        .as_str()
        .filter(|t| !t.is_empty() && t.chars().count() <= MAX_KEYS_TEXT)
        .ok_or_else(|| {
            refuse(
                "text",
                &format!("必须是 1 到 {MAX_KEYS_TEXT} 个字符的字符串"),
            )
        })?;
    Ok(text.to_owned())
}

pub fn parse_wait_for(fields: &Map<String, Value>) -> Result<WaitFor, ArgError> {
    only(fields, &["connection", "pattern", "quiet_ms", "timeout_s"])?;
    let what = match (fields.get("pattern"), fields.get("quiet_ms")) {
        (Some(p), None) => WaitArg::Pattern(pattern(p)?),
        (None, Some(q)) => WaitArg::QuietMs(quiet_ms(q)?),
        _ => {
            return Err(refuse(
                "pattern",
                "pattern 和 quiet_ms 必须给出且只能给出一个",
            ))
        }
    };
    let timeout_s = match fields.get("timeout_s") {
        None => EXEC_TIMEOUT_S,
        Some(_) => timeout(fields)?,
    };
    Ok(WaitFor {
        connection: connection(fields)?,
        what,
        timeout_s,
    })
}

fn pattern(value: &Value) -> Result<String, ArgError> {
    let bad = || {
        refuse(
            "pattern",
            &format!("必须是 1 到 {MAX_WAIT_PATTERN_CHARS} 个字符的字符串"),
        )
    };
    let text = value.as_str().ok_or_else(bad)?;
    if text.is_empty() || text.chars().count() > MAX_WAIT_PATTERN_CHARS {
        return Err(bad());
    }
    Ok(text.to_owned())
}

fn quiet_ms(value: &Value) -> Result<u64, ArgError> {
    value
        .as_u64()
        .filter(|n| (1..=MAX_QUIET_MS).contains(n))
        .ok_or_else(|| refuse("quiet_ms", &format!("必须是 1 到 {MAX_QUIET_MS} 的整数")))
}

pub fn parse_login(fields: &Map<String, Value>) -> Result<Login, ArgError> {
    only(
        fields,
        &["connection", "credential_ref", "username", "password"],
    )?;
    let credential_ref = fields
        .get("credential_ref")
        .and_then(Value::as_str)
        .map(|s| check_text("credential_ref", s, MAX_CREDENTIAL_REF_CHARS))
        .transpose()?;
    let username = fields
        .get("username")
        .and_then(Value::as_str)
        .map(|s| check_text("username", s, MAX_CREDENTIAL_REF_CHARS))
        .transpose()?;
    let password = fields
        .get("password")
        .and_then(Value::as_str)
        .map(str::to_owned);
    // At least one credential source is required.
    if credential_ref.is_none() && username.is_none() {
        return Err(refuse(
            "credential_ref",
            "credential_ref 或 username + password 必须提供其一",
        ));
    }
    Ok(Login {
        connection: connection(fields)?,
        credential_ref,
        username,
        password,
    })
}

pub fn parse_request_user_action(
    fields: &Map<String, Value>,
) -> Result<RequestUserAction, ArgError> {
    only(fields, &["instruction", "expected_observation"])?;
    Ok(RequestUserAction {
        instruction: text(fields, "instruction", MAX_CARD_TEXT_CHARS)?,
        expected_observation: text(fields, "expected_observation", MAX_CARD_TEXT_CHARS)?,
    })
}
