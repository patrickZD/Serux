//! What the window shows of an AI command on a Linux shell (T136, AC-181, plan 5.3).
//!
//! The wrapped line the shell echoes (`printf ...; cmd; printf ...`) and the two
//! marker lines are noise to a person reading the terminal. While an action runs,
//! the bytes on their way to the window pass through this fold: the echo becomes
//! one line, an AI mark and the command as the model wrote it; the begin marker line
//! and the end marker line go; the output between them is untouched.
//!
//! This is the display path only. The recording keeps the raw bytes, wrapped line
//! and markers included (RL-16), and the AI reads the raw screen. A marker with
//! another nonce is not ours and is shown like any other text, so a program cannot
//! hide its output by printing something marker-shaped.
//!
//! The mark (maintainer 2026-12-03, mockup compare options G and F): the command, two
//! spaces and the plain text `[AI]` in green (SGR 32), so the line is ordinary terminal text
//! that is copied and searched as it is. Around it go two private marks with no text,
//! `ESC ] 7701 ; ai-begin BEL` before the command and `ESC ] 7701 ; ai-end BEL` after the
//! tag. The window washes the rows between them with a faint color, rows a long command
//! wraps onto included (the window owns the colors, RL-19).

use regex::bytes::Regex;

use crate::profile::Profile;
use crate::sentinel::{wrap, WrapError};

/// The private OSC number of the AI mark. The window registers a handler for it.
pub const OSC_AI: u16 = 7701;

/// Most bytes a marker line can have between its start and its end.
const MARKER_LINE_SLACK: usize = 24;

/// The tag after the command. Plain text, so it is what a person copies and searches.
const TAG: &str = "[AI]";
const ESC: char = '\u{1b}';
const BEL: char = '\u{7}';
const CRLF: &str = "\r\n";

/// The line the window shows for an AI command: the begin mark, the command, the tag
/// in green, the end mark, and a line break. Control characters of the command are replaced.
pub fn ai_line(command: &str) -> Vec<u8> {
    let shown: String = command
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let begin = format!("{ESC}]{OSC_AI};ai-begin{BEL}");
    let end = format!("{ESC}]{OSC_AI};ai-end{BEL}");
    format!("{begin}{shown}  {ESC}[32m{TAG}{ESC}[0m{end}{CRLF}").into_bytes()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Matching the echo of the wrapped line.
    Echo,
    /// Echo done; waiting for the begin marker line.
    Begin,
    /// Between the markers.
    Output,
    /// Echo matching failed (long command truncated by the terminal). The
    /// sentinel markers are still hiding: `Fallback` scans for the begin and
    /// end marker lines by prefix, emits `ai_line` when the begin is seen, and
    /// hides the end marker. Device output between them passes through.
    Fallback,
    /// Folded, or given up: everything passes through.
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Esc {
    None,
    /// Saw ESC, waiting for what kind of sequence follows.
    Start,
    Csi,
    Osc,
}

impl Esc {
    /// The state after `b`, inside an escape sequence.
    fn next(self, b: u8) -> Self {
        match self {
            Self::Start if b == b'[' => Self::Csi,
            Self::Start if b == b']' => Self::Osc,
            Self::Start => Self::None,
            Self::Csi if (0x40..=0x7e).contains(&b) => Self::None,
            Self::Csi => Self::Csi,
            Self::Osc if b == 0x07 => Self::None,
            Self::Osc if b == 0x1b => Self::Start,
            Self::Osc => Self::Osc,
            Self::None => Self::None,
        }
    }
}

pub struct SentinelFold {
    phase: Phase,
    command: String,
    wire: Vec<u8>,
    begin: Vec<u8>,
    /// `__SRX_E_<nonce>_`: the fixed start of the end marker line.
    end_head: Vec<u8>,
    /// A break, the end marker line with its number, and its break.
    end: Regex,
    /// Bytes matched in the echo so far.
    pos: usize,
    esc: Esc,
    /// Bytes held back: the echo being matched, or what may still become a marker.
    held: Vec<u8>,
    /// The last byte shown ended a line (or nothing has been shown yet).
    at_line_start: bool,
    /// The nonce used in sentinel markers, extracted from `begin`.
    nonce: Vec<u8>,
    /// Nonces from previous commands whose markers may still be in the display
    /// pipeline. When the display task falls behind the execution task, the new
    /// fold sees stale markers; they are suppressed instead of shown.
    stale_nonces: Vec<Vec<u8>>,
}

impl SentinelFold {
    /// A fold for `command` wrapped with `nonce`. The nonce must be the one that
    /// went into the wrapped line.
    pub fn new(profile: &Profile, command: &str, nonce: &str) -> Result<Self, WrapError> {
        Self::build(profile, command, command, nonce, &[])
    }

    /// A fold that also knows nonces from previous commands. Stale markers with
    /// those nonces are suppressed so they never reach the window when the
    /// display task falls behind the execution task.
    pub fn new_with_stale(
        profile: &Profile,
        command: &str,
        nonce: &str,
        stale: &[String],
    ) -> Result<Self, WrapError> {
        Self::build(profile, command, command, nonce, stale)
    }

    /// A fold for a command that is typed as `typed` and shown as `command`: a `sudo`
    /// command is rewritten before it is typed, so the console echoes the rewritten line,
    /// while the window shows what the model wrote.
    pub fn with_echo(
        profile: &Profile,
        command: &str,
        typed: &str,
        nonce: &str,
    ) -> Result<Self, WrapError> {
        Self::build(profile, command, typed, nonce, &[])
    }

    /// Full constructor with an optional `typed` override and stale nonces.
    pub fn with_echo_and_stale(
        profile: &Profile,
        command: &str,
        typed: &str,
        nonce: &str,
        stale: &[String],
    ) -> Result<Self, WrapError> {
        Self::build(profile, command, typed, nonce, stale)
    }

    fn build(
        profile: &Profile,
        command: &str,
        typed: &str,
        nonce: &str,
        stale: &[String],
    ) -> Result<Self, WrapError> {
        let wire = wrap(profile, typed, nonce)?.into_bytes();
        let end_text = profile.completion.end_pattern.replace("{nonce}", nonce);
        let end_head = end_text.split('(').next().unwrap_or_default().to_owned();
        let end = Regex::new(&format!(r"(?:\r?\n){end_text}(?:\r?\n)")).map_err(|_| WrapError)?;
        Ok(Self {
            phase: Phase::Echo,
            command: command.to_owned(),
            wire,
            begin: profile
                .completion
                .begin_pattern
                .replace("{nonce}", nonce)
                .into_bytes(),
            end_head: end_head.into_bytes(),
            end,
            pos: 0,
            esc: Esc::None,
            held: Vec::new(),
            at_line_start: true,
            nonce: nonce.as_bytes().to_vec(),
            stale_nonces: stale.iter().map(|s| s.as_bytes().to_vec()).collect(),
        })
    }

    /// The nonce this fold uses, so the caller can pass it as a stale nonce to
    /// the next fold.
    pub fn nonce(&self) -> &[u8] {
        &self.nonce
    }

    /// The fold is over: the end marker was seen, or it gave up.
    pub fn is_done(&self) -> bool {
        self.phase == Phase::Off
    }

    /// The bytes to show for `bytes` that came from the device.
    pub fn apply(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len());
        let mut rest = bytes;
        while !rest.is_empty() {
            rest = match self.phase {
                Phase::Echo => self.in_echo(rest, &mut out),
                Phase::Begin => self.in_begin(rest, &mut out),
                Phase::Output => self.in_output(rest, &mut out),
                Phase::Fallback => self.in_fallback(rest, &mut out),
                Phase::Off => {
                    out.extend_from_slice(rest);
                    &rest[rest.len()..]
                }
            };
        }
        out
    }

    /// The action is over: the bytes still held back, and the fold is off.
    pub fn finish(&mut self) -> Vec<u8> {
        self.phase = Phase::Off;
        std::mem::take(&mut self.held)
    }

    /// Match the echo of the wrapped line. A break the console inserts when it wraps
    /// the line, and escape sequences it draws, do not count as characters.
    fn in_echo<'a>(&mut self, rest: &'a [u8], out: &mut Vec<u8>) -> &'a [u8] {
        for (i, &b) in rest.iter().enumerate() {
            if self.esc != Esc::None {
                self.held.push(b);
                self.esc = self.esc.next(b);
            } else if self.pos == 0 && b != self.wire[0] {
                // Not the echo yet: something the device printed on its own.
                // Buffer the whole line so garbled echo text (which contains
                // literal marker patterns from the printf arguments) is never
                // shown to the person. At the newline the line is judged:
                // - contains the nonce → garbled echo, suppress;
                // - matches the begin marker → enter Fallback;
                // - otherwise → show it as device output.
                self.held.push(b);
                if b == b'\n' {
                    let body = strip_breaks(&self.held);
                    if body == self.begin.as_slice() {
                        // The begin marker arrived before any echo: Fallback.
                        self.phase = Phase::Fallback;
                        return &rest[i + 1..];
                    } else if is_stale_marker(strip_breaks_both(body), &self.stale_nonces) {
                        // Stale marker from a previous command — suppress.
                        self.held.clear();
                    } else if is_garbled_echo(&self.held, &self.nonce) {
                        // Garbled echo line — suppress entirely.
                        self.held.clear();
                    } else {
                        // Not an echo, not a marker: show and enter Fallback
                        // so sentinel markers in subsequent lines are hidden.
                        let held = std::mem::take(&mut self.held);
                        self.shown(&held, out);
                        self.phase = Phase::Fallback;
                        return &rest[i + 1..];
                    }
                }
            } else if b == 0x1b {
                self.held.push(b);
                self.esc = Esc::Start;
            } else if b == self.wire[self.pos] {
                self.held.push(b);
                self.pos += 1;
                if self.pos == self.wire.len() {
                    self.held.clear();
                    self.shown(&ai_line(&self.command), out);
                    self.phase = Phase::Begin;
                    return &rest[i + 1..];
                }
            } else if self.pos > 0 && (b == b'\r' || b == b'\n') {
                self.held.push(b);
            } else {
                // Echo matching failed (e.g. the terminal truncated or rewrote
                // the long command). Fall back to scanning for sentinel markers
                // so they never leak to the display.
                let held = std::mem::take(&mut self.held);
                if !is_garbled_echo(&held, &self.nonce) {
                    self.shown(&held, out);
                    self.shown(&[b], out);
                }
                self.phase = Phase::Fallback;
                return &rest[i + 1..];
            }
        }
        &rest[rest.len()..]
    }

    /// After the echo: breaks, escape sequences, then the begin marker line. Anything
    /// else means the command did not start as wrapped; show what was held.
    fn in_begin<'a>(&mut self, rest: &'a [u8], out: &mut Vec<u8>) -> &'a [u8] {
        self.held.extend_from_slice(rest);
        let visible = visible(&self.held);
        let text: Vec<u8> = visible.iter().map(|&(_, b)| b).collect();
        let body_at = text
            .iter()
            .position(|b| !matches!(b, b'\r' | b'\n'))
            .unwrap_or(text.len());
        let body = &text[body_at..];
        if body.is_empty() || (self.begin.starts_with(body)) {
            return &rest[rest.len()..];
        }
        let Some(after) = body.strip_prefix(self.begin.as_slice()) else {
            // The begin marker was not what we expected; fall back to scanning
            // so the end marker is still hidden.
            let held = std::mem::take(&mut self.held);
            self.shown(&held, out);
            self.phase = Phase::Fallback;
            return &rest[rest.len()..];
        };
        match after {
            [] | [b'\r'] => {}
            _ => {
                // The marker line is whole: its break is the byte after the marker.
                let line_end =
                    body_at + self.begin.len() + after.iter().take_while(|b| **b == b'\r').count();
                let raw_end = visible[line_end].0 + 1;
                let remainder = self.held.split_off(raw_end);
                self.held.clear();
                self.phase = Phase::Output;
                let _ = self.in_output(&remainder, out);
            }
        }
        &rest[rest.len()..]
    }

    /// Between the markers: show the output, but keep back a trailing break and a
    /// line that may turn out to be the end marker.
    fn in_output<'a>(&mut self, rest: &'a [u8], out: &mut Vec<u8>) -> &'a [u8] {
        self.held.extend_from_slice(rest);
        if let Some(found) = self.end.find(&self.held) {
            let (start, end) = (found.start(), found.end());
            let before = self.held[..start].to_vec();
            let after = self.held[end..].to_vec();
            self.held.clear();
            self.shown(&before, out);
            // The break before the marker belongs to the wrapping when the output
            // already ended its line; when it did not, it is the one that ends it.
            if !self.at_line_start {
                self.shown(b"\r\n", out);
            }
            self.phase = Phase::Off;
            self.shown(&after, out);
            return &rest[rest.len()..];
        }
        let keep = self.tail_to_keep();
        let emit = self.held.len() - keep;
        let ready: Vec<u8> = self.held.drain(..emit).collect();
        self.shown(&ready, out);
        &rest[rest.len()..]
    }

    /// How many bytes at the end of `held` may still become a break and the end
    /// marker line: the break before the last line, and that line if it can still be
    /// the marker.
    fn tail_to_keep(&self) -> usize {
        let held = &self.held;
        let Some(nl) = held.iter().rposition(|&b| b == b'\n') else {
            return usize::from(held.last() == Some(&b'\r'));
        };
        // A lone carriage return may be the first half of the break before the marker.
        if &held[nl + 1..] == b"\r" {
            return 1;
        }
        if !self.could_be_marker(&held[nl + 1..]) {
            return 0;
        }
        let break_at = if nl > 0 && held[nl - 1] == b'\r' {
            nl - 1
        } else {
            nl
        };
        held.len() - break_at
    }

    /// `line` is the start of an end marker line, or a whole one still without its
    /// break.
    fn could_be_marker(&self, line: &[u8]) -> bool {
        if self.end_head.starts_with(line) {
            return true;
        }
        let Some(rest) = line.strip_prefix(self.end_head.as_slice()) else {
            return false;
        };
        rest.len() <= MARKER_LINE_SLACK
            && rest
                .iter()
                .all(|b| b.is_ascii_digit() || matches!(b, b'_' | b'\r'))
    }

    /// Bytes handed to the window; remember whether the line is at its start.
    fn shown(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        if let Some(last) = bytes.last() {
            self.at_line_start = *last == b'\n';
        }
        out.extend_from_slice(bytes);
    }

    /// Whether `line` could be the prefix of a stale marker line. Used to hold
    /// back bytes in the incomplete-line branch of `in_fallback` and `in_echo`.
    fn could_start_stale(&self, line: &[u8]) -> bool {
        for nonce in &self.stale_nonces {
            let begin = [b"__SRX_B_" as &[u8], nonce, b"__"].concat();
            if begin.starts_with(line) || line.starts_with(&begin) {
                return true;
            }
            let end_head = [b"__SRX_E_" as &[u8], nonce, b"_"].concat();
            if end_head.starts_with(line) || line.starts_with(&end_head) {
                return true;
            }
        }
        false
    }

    /// Echo matching failed; scan for sentinel markers by their text prefix so
    /// they are never shown. Everything else (the garbled echo, the command
    /// output) passes through.
    fn in_fallback<'a>(&mut self, rest: &'a [u8], out: &mut Vec<u8>) -> &'a [u8] {
        self.held.extend_from_slice(rest);
        // Process held buffer line by line.
        loop {
            let nl_pos = self.held.iter().position(|&b| b == b'\n');
            let Some(nl) = nl_pos else {
                // No complete line yet. Check if what we have could still be a
                // marker prefix; if so, keep holding it.
                let line_start = strip_cr(&self.held);
                if self.begin.starts_with(line_start)
                    || self.end_head.starts_with(line_start)
                    || self.could_start_stale(line_start)
                {
                    break;
                }
                // Not a marker prefix — flush everything unless it is a
                // garbled echo fragment containing our nonce.
                if !is_garbled_echo(&self.held, &self.nonce) {
                    let held = std::mem::take(&mut self.held);
                    self.shown(&held, out);
                } else {
                    self.held.clear();
                }
                break;
            };
            // Complete line including the \n.
            let line_end = nl + 1;
            let line = self.held[..line_end].to_vec();
            let trimmed = strip_cr(&line[..line.len() - 1]);
            // Also strip a leading \r\n that may precede the marker.
            let body = strip_breaks(trimmed);

            if body == self.begin.as_slice() {
                // Begin marker: suppress the line, emit the ai_line.
                self.held.drain(..line_end);
                self.shown(&ai_line(&self.command), out);
            } else if body.starts_with(self.end_head.as_slice())
                && self.could_be_marker(body)
                && body.len() > self.end_head.len()
            {
                // End marker: suppress and transition to Off.
                self.held.drain(..line_end);
                self.phase = Phase::Off;
                let remainder = std::mem::take(&mut self.held);
                self.shown(&remainder, out);
                break;
            } else if body.starts_with(self.end_head.as_slice()) && self.could_be_marker(body) {
                // Partial end marker — keep holding.
                break;
            } else if is_stale_marker(strip_breaks_both(body), &self.stale_nonces) {
                // Stale marker from a previous command — suppress.
                self.held.drain(..line_end);
            } else if is_garbled_echo(&line, &self.nonce) {
                // Garbled echo fragment — suppress it so marker-like text
                // from the printf arguments does not leak to the window.
                self.held.drain(..line_end);
            } else {
                // Normal output line — show it.
                let chunk: Vec<u8> = self.held.drain(..line_end).collect();
                self.shown(&chunk, out);
            }
        }
        &rest[rest.len()..]
    }
}

/// The bytes of `raw` that are not part of an escape sequence, each with its place
/// in `raw`.
fn visible(raw: &[u8]) -> Vec<(usize, u8)> {
    let mut esc = Esc::None;
    let mut out = Vec::new();
    for (i, &b) in raw.iter().enumerate() {
        if esc != Esc::None {
            esc = esc.next(b);
        } else if b == 0x1b {
            esc = Esc::Start;
        } else {
            out.push((i, b));
        }
    }
    out
}

/// Strip trailing `\r` from a byte slice.
fn strip_cr(s: &[u8]) -> &[u8] {
    s.strip_suffix(b"\r").unwrap_or(s)
}

/// Strip leading `\r` and `\n` from a byte slice.
fn strip_breaks(s: &[u8]) -> &[u8] {
    let start = s.iter().position(|b| !matches!(b, b'\r' | b'\n'));
    match start {
        Some(i) => &s[i..],
        None => &[],
    }
}

/// Strip leading and trailing `\r` and `\n` from a byte slice.
fn strip_breaks_both(s: &[u8]) -> &[u8] {
    let s = strip_breaks(s);
    let end = s.iter().rposition(|b| !matches!(b, b'\r' | b'\n'));
    match end {
        Some(i) => &s[..=i],
        None => &[],
    }
}

/// Whether `haystack` contains `needle` as a contiguous subsequence.
fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// A line is a garbled echo fragment when it contains the nonce alongside
/// printf-related text (`printf` or `%s` or `%d`), because the terminal echoed
/// the wrapped command line back. A bare marker line `__SRX_E_<nonce>_0__` is
/// NOT a garbled echo — it is either a real marker or device output.
fn is_garbled_echo(line: &[u8], nonce: &[u8]) -> bool {
    contains_bytes(line, nonce) && (contains_bytes(line, b"printf") || contains_bytes(line, b"%s"))
}

/// A line whose body (after stripping breaks and CR) is a sentinel marker from
/// one of the stale nonces. These are leftovers from a previous command that
/// the display task has not caught up with yet.
fn is_stale_marker(body: &[u8], stale: &[Vec<u8>]) -> bool {
    if stale.is_empty() || body.len() < 10 {
        return false;
    }
    for nonce in stale {
        // __SRX_B_<nonce>__
        let begin = [b"__SRX_B_" as &[u8], nonce, b"__"].concat();
        if body == begin.as_slice() {
            return true;
        }
        // __SRX_E_<nonce>_<digits>__
        let end_head = [b"__SRX_E_" as &[u8], nonce, b"_"].concat();
        if body.starts_with(&end_head)
            && body.ends_with(b"__")
            && body[end_head.len()..body.len() - 2]
                .iter()
                .all(|b| b.is_ascii_digit())
        {
            return true;
        }
    }
    false
}
