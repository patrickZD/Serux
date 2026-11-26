//! The state of a Linux shell console, read from what the device prints
//! (DESIGN.md 4.6.3, AC-165, T130).
//!
//! The machine sees output bytes and a clock, nothing else. It never looks at what
//! a model said: the state decides what the model may do, so it must not depend on
//! the model (RL-04). `run_command` is only taken in `shell_idle`.
//!
//! How a state is chosen after output: the alternate screen wins; then the last,
//! unfinished line is matched against the pager, credential and shell prompts; then
//! boot output, only while the state is still `unknown` or `boot_log`; any other
//! output after an idle prompt, a login or a pager means something is running.

use std::fmt;

use serux_term::ansi::Stripper;

use crate::profile::{CredentialKind, Profile};

/// How long boot output may be silent before the state is `unknown` again.
pub const STATE_TIMEOUT_MS: u64 = 3000;

/// Longest unfinished line kept. Older text is dropped: the prompt is at the end.
const MAX_LINE_BYTES: usize = 4096;

/// Longest alternate-screen sequence, `ESC [ ? 1049 h`, less one byte: what is kept
/// between chunks so a sequence cut in two is still found.
const ALT_CARRY: usize = 7;

const ALT_ENTER: [&[u8]; 3] = [b"\x1b[?1049h", b"\x1b[?1047h", b"\x1b[?47h"];
const ALT_LEAVE: [&[u8]; 3] = [b"\x1b[?1049l", b"\x1b[?1047l", b"\x1b[?47l"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleState {
    Unknown,
    BootLog,
    LoginPrompt,
    CredentialPrompt,
    ShellIdle,
    /// A person typed something that was not sent with Enter (T131).
    ShellDirty,
    Pager,
    Busy,
    FullscreenTui,
}

impl ConsoleState {
    /// The name the audit and the window use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::BootLog => "boot_log",
            Self::LoginPrompt => "login_prompt",
            Self::CredentialPrompt => "credential_prompt",
            Self::ShellIdle => "shell_idle",
            Self::ShellDirty => "shell_dirty",
            Self::Pager => "pager",
            Self::Busy => "busy",
            Self::FullscreenTui => "fullscreen_tui",
        }
    }

    /// `run_command` is taken here and nowhere else.
    pub fn check_run_command(self) -> Result<(), NotIdle> {
        match self {
            Self::ShellIdle => Ok(()),
            state => Err(NotIdle { state }),
        }
    }
}

/// `run_command` was refused because the console is not at an idle prompt. It
/// carries the state so the model can be told what the console is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotIdle {
    pub state: ConsoleState,
}

impl fmt::Display for NotIdle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the console is not at a shell prompt (state: {})",
            self.state.as_str()
        )
    }
}

impl std::error::Error for NotIdle {}

pub struct StateMachine {
    profile: Profile,
    state: ConsoleState,
    stripper: Stripper,
    /// Raw bytes kept between chunks to find alternate-screen sequences.
    raw_tail: Vec<u8>,
    alt_screen: bool,
    /// The unfinished last line, as bytes (the device may not send UTF-8).
    line: Vec<u8>,
    /// A carriage return came and the next character starts the line over.
    cr_pending: bool,
    last_output_ms: u64,
}

/// What one chunk did, before the state is chosen.
#[derive(Default)]
struct Seen {
    arrived: bool,
    boot_line: bool,
    left_alt: bool,
}

impl StateMachine {
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            state: ConsoleState::Unknown,
            stripper: Stripper::new(),
            raw_tail: Vec::new(),
            alt_screen: false,
            line: Vec::new(),
            cr_pending: false,
            last_output_ms: 0,
        }
    }

    pub fn state(&self) -> ConsoleState {
        self.state
    }

    /// Take output from the device at `now_ms`. Returns the new state when it
    /// changed.
    pub fn feed(&mut self, bytes: &[u8], now_ms: u64) -> Option<ConsoleState> {
        let mut seen = Seen::default();
        self.scan_alt_screen(bytes, &mut seen);
        let text = self.stripper.strip(bytes);
        seen.arrived = !text.is_empty();
        if seen.arrived {
            self.last_output_ms = now_ms;
        }
        for &b in &text {
            self.take_byte(b, &mut seen);
        }
        let next = self.choose(&seen);
        self.change_to(next)
    }

    /// Let time pass. Boot output that has gone silent is no longer a boot.
    pub fn tick(&mut self, now_ms: u64) -> Option<ConsoleState> {
        let silent = now_ms.saturating_sub(self.last_output_ms) >= STATE_TIMEOUT_MS;
        if self.state == ConsoleState::BootLog && silent {
            return self.change_to(ConsoleState::Unknown);
        }
        None
    }

    fn change_to(&mut self, next: ConsoleState) -> Option<ConsoleState> {
        (next != self.state).then(|| {
            self.state = next;
            next
        })
    }

    /// Find alternate-screen switches in the raw bytes, in order, so an enter
    /// followed by a leave in one chunk ends outside it.
    fn scan_alt_screen(&mut self, bytes: &[u8], seen: &mut Seen) {
        let mut window = std::mem::take(&mut self.raw_tail);
        let old = window.len();
        window.extend_from_slice(bytes);
        let mut hits: Vec<(usize, bool)> = Vec::new();
        for (patterns, enter) in [(&ALT_ENTER, true), (&ALT_LEAVE, false)] {
            for pattern in patterns {
                for (at, w) in window.windows(pattern.len()).enumerate() {
                    // Only matches that end in the new bytes: the rest were seen before.
                    if w == *pattern && at + pattern.len() > old {
                        hits.push((at, enter));
                    }
                }
            }
        }
        hits.sort_unstable();
        for (_, enter) in hits {
            if enter {
                self.alt_screen = true;
            } else if self.alt_screen {
                self.alt_screen = false;
                seen.left_alt = true;
            }
        }
        let keep = ALT_CARRY.min(window.len());
        self.raw_tail = window[window.len() - keep..].to_vec();
    }

    fn take_byte(&mut self, b: u8, seen: &mut Seen) {
        match b {
            b'\n' => {
                let line = String::from_utf8_lossy(&self.line).into_owned();
                if self.profile.is_boot_line(&line) {
                    seen.boot_line = true;
                }
                self.line.clear();
                self.cr_pending = false;
            }
            b'\r' => self.cr_pending = true,
            0x08 => {
                self.line.pop();
            }
            b'\t' | 0x20..=0xff => {
                if std::mem::take(&mut self.cr_pending) {
                    self.line.clear();
                }
                self.line.push(b);
                if self.line.len() > MAX_LINE_BYTES {
                    let over = self.line.len() - MAX_LINE_BYTES;
                    self.line.drain(..over);
                }
            }
            // Other control bytes (bell, null) have no place in a line.
            _ => {}
        }
    }

    fn choose(&self, seen: &Seen) -> ConsoleState {
        if self.alt_screen {
            return ConsoleState::FullscreenTui;
        }
        let line = String::from_utf8_lossy(&self.line);
        if self.profile.is_pager(&line) {
            return ConsoleState::Pager;
        }
        match self.profile.credential_prompt(&line) {
            Some(CredentialKind::LoginUser) => return ConsoleState::LoginPrompt,
            Some(_) => return ConsoleState::CredentialPrompt,
            None => {}
        }
        if self.profile.is_prompt(&line) {
            return ConsoleState::ShellIdle;
        }
        self.without_a_prompt(seen)
    }

    /// The last line is not a prompt: what the output that came means.
    fn without_a_prompt(&self, seen: &Seen) -> ConsoleState {
        use ConsoleState::{BootLog, Busy, Unknown};
        let boot_possible = matches!(self.state, Unknown | BootLog);
        if boot_possible && seen.boot_line {
            return BootLog;
        }
        if seen.left_alt {
            return Busy;
        }
        match self.state {
            // Output after a prompt, a login or a pager: something is running.
            ConsoleState::ShellIdle
            | ConsoleState::LoginPrompt
            | ConsoleState::CredentialPrompt
            | ConsoleState::Pager
            | ConsoleState::FullscreenTui
                if seen.arrived =>
            {
                Busy
            }
            state => state,
        }
    }
}
