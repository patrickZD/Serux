//! The risk of `send_keys` by console state (DESIGN.md 4.6.3, 4.8.2).
//!
//! Keys are not commands, so they are not read by the lexer: the level comes
//! from the state the console is in and from which key it is. The matrix was
//! approved on 2026-11-27 and is the only place it is written down.

use serux_types::risk::Risk;

use crate::classify::classify;

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;

/// F1 to F12.
pub const MAX_FUNCTION_KEY: u8 = 12;

/// A key the model may name. The set is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Enter,
    CtrlC,
    Esc,
    Q,
    Up,
    Down,
    Left,
    Right,
    /// F1 to F12.
    F(u8),
}

impl Key {
    /// The name the model uses.
    pub fn name(self) -> String {
        match self {
            Key::Enter => "enter".to_owned(),
            Key::CtrlC => "ctrl_c".to_owned(),
            Key::Esc => "esc".to_owned(),
            Key::Q => "q".to_owned(),
            Key::Up => "up".to_owned(),
            Key::Down => "down".to_owned(),
            Key::Left => "left".to_owned(),
            Key::Right => "right".to_owned(),
            Key::F(n) => format!("f{n}"),
        }
    }

    /// What a terminal sends for the key (xterm sequences).
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Key::Enter => b"\r",
            Key::CtrlC => b"\x03",
            Key::Esc => b"\x1b",
            Key::Q => b"q",
            Key::Up => b"\x1b[A",
            Key::Down => b"\x1b[B",
            Key::Right => b"\x1b[C",
            Key::Left => b"\x1b[D",
            Key::F(n) => function_key(n),
        }
    }
}

fn function_key(n: u8) -> &'static [u8] {
    match n {
        1 => b"\x1bOP",
        2 => b"\x1bOQ",
        3 => b"\x1bOR",
        4 => b"\x1bOS",
        5 => b"\x1b[15~",
        6 => b"\x1b[17~",
        7 => b"\x1b[18~",
        8 => b"\x1b[19~",
        9 => b"\x1b[20~",
        10 => b"\x1b[21~",
        11 => b"\x1b[23~",
        _ => b"\x1b[24~",
    }
}

/// A key by its name. Names are lower case and exact.
pub fn parse_key(name: &str) -> Option<Key> {
    match name {
        "enter" => Some(Key::Enter),
        "ctrl_c" => Some(Key::CtrlC),
        "esc" => Some(Key::Esc),
        "q" => Some(Key::Q),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        _ => function_name(name),
    }
}

fn function_name(name: &str) -> Option<Key> {
    let digits = name.strip_prefix('f')?;
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u8 = digits.parse().ok()?;
    (1..=MAX_FUNCTION_KEY).contains(&n).then_some(Key::F(n))
}

/// The console states that matter for keys (DESIGN.md 4.6.3). The app maps its
/// own state type onto this one, so the policy depends on nothing but types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Unknown,
    BootLog,
    BootloaderIdle,
    UefiShellIdle,
    ShellIdle,
    McuIdle,
    Busy,
    Pager,
    FullscreenTui,
    LoginPrompt,
    CredentialPrompt,
    ShellDirty,
}

/// What the model wants typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyInput<'a> {
    Keys(&'a [Key]),
    Text(&'a str),
}

/// Why keys are not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    /// Nothing may be typed in this state: a login has its own tool, a
    /// credential is filled by Serux or typed by the person, and the person is
    /// typing.
    State(KeyState),
    Empty,
    /// A line break or a control character in text: one line break is `enter`.
    Text,
}

/// The level of typing `input` in `state`.
pub fn classify_keys(input: KeyInput<'_>, state: KeyState) -> Result<Risk, KeyRefusal> {
    if matches!(
        state,
        KeyState::LoginPrompt | KeyState::CredentialPrompt | KeyState::ShellDirty
    ) {
        return Err(KeyRefusal::State(state));
    }
    match input {
        KeyInput::Keys([]) => Err(KeyRefusal::Empty),
        KeyInput::Keys(keys) => Ok(keys
            .iter()
            .map(|k| key_risk(*k, state))
            .max()
            .unwrap_or(Risk::U)),
        KeyInput::Text("") => Err(KeyRefusal::Empty),
        KeyInput::Text(text) => text_risk(text),
    }
}

fn key_risk(key: Key, state: KeyState) -> Risk {
    match (state, key) {
        (KeyState::FullscreenTui, _) => Risk::U,
        (_, Key::F(_)) => Risk::U,
        (KeyState::Pager, Key::Q) => Risk::R0,
        _ => Risk::R1,
    }
}

/// Text is at least `U`: the console may not be at a shell, and what is typed
/// there is not a command line the lexer was made for. It is also never lower
/// than the same text as a command, so a forbidden word stays forbidden.
fn text_risk(text: &str) -> Result<Risk, KeyRefusal> {
    if text.chars().any(|c| c.is_control() && c != '\t') {
        return Err(KeyRefusal::Text);
    }
    Ok(classify(text).risk.max(Risk::U))
}
