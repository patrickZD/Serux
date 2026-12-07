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

impl NotIdle {
    /// The command should wait and be tried again, not be refused for good: a
    /// person is in the middle of typing.
    pub fn waits(&self) -> bool {
        self.state == ConsoleState::ShellDirty
    }
}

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
    /// Characters a person typed at the prompt that have not been sent with Enter.
    pending_input: usize,
}

/// What one chunk did, before the state is chosen.
#[derive(Default)]
struct Seen {
    arrived: bool,
    boot_line: bool,
    left_alt: bool,
    /// Every completed line in this chunk matched the kernel timestamp pattern.
    /// When true and ShellIdle, the output is async driver noise rather than a
    /// running command, so the state stays idle instead of flipping to Busy.
    only_kernel_noise: bool,
    /// At least one line was completed in this chunk (the flag is meaningful).
    any_line_done: bool,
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
            pending_input: 0,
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

    /// A person has typed something at the prompt that was not sent (`shell_dirty`).
    /// The approval card shows this as "the terminal has uncommitted input".
    pub fn uncommitted_input(&self) -> bool {
        self.state == ConsoleState::ShellDirty
    }

    /// Take what a person typed at `now`, before the device echoes it. Only the
    /// person's own bytes count, never anything an AI sent. Returns the new state
    /// when it changed.
    pub fn user_input(&mut self, bytes: &[u8]) -> Option<ConsoleState> {
        if !matches!(
            self.state,
            ConsoleState::ShellIdle | ConsoleState::ShellDirty
        ) {
            // Keys for a running program, a pager or a full-screen editor.
            return None;
        }
        self.pending_input = count_pending(self.pending_input, bytes);
        let next = match (self.pending_input, self.state) {
            (0, ConsoleState::ShellDirty) => ConsoleState::ShellIdle,
            (n, _) if n > 0 => ConsoleState::ShellDirty,
            (_, state) => state,
        };
        self.change_to(next)
    }

    fn change_to(&mut self, next: ConsoleState) -> Option<ConsoleState> {
        if next != ConsoleState::ShellDirty {
            // A prompt from the device, or any other state, means the line is not
            // being typed any more.
            self.pending_input = 0;
        }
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
                let is_kernel = self.profile.is_boot_line(&line);
                if is_kernel {
                    seen.boot_line = true;
                }
                // A kernel timestamp line may be appended to a prompt on the
                // same screen line (the device prints it without a leading \n),
                // so `is_boot_line` (anchored at ^) does not match. Use a
                // broader contains-check for the idle-retention logic only.
                let has_kernel_ts = is_kernel || contains_kernel_timestamp(&line);
                // Track whether all completed lines are kernel timestamp noise.
                if seen.any_line_done {
                    if !has_kernel_ts {
                        seen.only_kernel_noise = false;
                    }
                } else {
                    seen.only_kernel_noise = has_kernel_ts;
                    seen.any_line_done = true;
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
        // Async kernel driver lines (e.g. wlan, cnss) can arrive at any time on
        // embedded boards. When every completed line in this chunk matched the
        // kernel timestamp pattern and the line buffer is empty or still building
        // another kernel line, the shell is still idle — no command is running.
        if self.state == ConsoleState::ShellIdle
            && seen.only_kernel_noise
            && seen.any_line_done
            && (self.line.is_empty() || self.line_looks_kernel())
        {
            return ConsoleState::ShellIdle;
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

    /// The incomplete line buffer starts with `[` followed by optional spaces
    /// and a digit — the prefix of a kernel timestamp like `[ 2090.76`.
    fn line_looks_kernel(&self) -> bool {
        let trimmed = self.line.iter().skip_while(|&&b| b == b'[' || b == b' ');
        matches!(self.line.first(), Some(b'['))
            && trimmed.clone().next().is_some_and(|b| b.is_ascii_digit())
    }
}

/// A line contains a kernel timestamp like `[ 2090.764768]` somewhere in it.
/// Used only by the idle-retention logic so a prompt line followed by async
/// kernel output is not mistaken for a running command.
fn contains_kernel_timestamp(line: &str) -> bool {
    // Look for `[` whitespace* digits `.` digits `]` anywhere in the line.
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            let mut j = i + 1;
            // Skip spaces.
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            // Need at least one digit, then `.`, then at least one digit, then `]`.
            let d_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > d_start && j < bytes.len() && bytes[j] == b'.' {
                j += 1;
                let f_start = j;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j > f_start && j < bytes.len() && bytes[j] == b']' {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// `pending` characters on the line, after a person sent `bytes`.
fn count_pending(mut pending: usize, bytes: &[u8]) -> usize {
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        match b {
            // Enter sends the line; Ctrl+C and Ctrl+U throw it away.
            b'\r' | b'\n' | 0x03 | 0x15 => pending = 0,
            0x08 | 0x7f => pending = pending.saturating_sub(1),
            0x1b => {
                let (recalled, used) = escape_sequence(&bytes[i..]);
                // Up and down bring a line back from the history: text of unknown length.
                if recalled {
                    pending = pending.max(1);
                }
                i += used;
            }
            // The first byte of a character counts; its continuation bytes do not.
            0x20..=0x7e | 0xc0..=0xff => pending += 1,
            _ => {}
        }
    }
    pending
}

/// For the bytes after an ESC: whether it was an up or down arrow, and how many
/// bytes the sequence used.
fn escape_sequence(rest: &[u8]) -> (bool, usize) {
    match rest {
        [b'[' | b'O', last @ ..] => {
            // CSI parameters, then a final byte in 0x40..=0x7e.
            let params = last
                .iter()
                .take_while(|b| !(0x40..=0x7e).contains(*b))
                .count();
            let used = 1 + params + usize::from(params < last.len());
            let arrow = last.get(params).is_some_and(|f| matches!(f, b'A' | b'B'));
            (arrow, used)
        }
        [] => (false, 0),
        _ => (false, 1),
    }
}
