//! The one-line check before a command goes to a serial shell (DESIGN.md 4.7.2
//! step 2, AC-164).
//!
//! The command is wrapped into one line with markers and typed into a shell.
//! Anything that would make that line end early, wait for more, run in the
//! background or turn the rest into a comment would break the markers, so it is
//! refused here and the reason goes back to the AI.

use std::fmt;

/// `<MAX_SERIAL_CMD_BYTES>`: below the line buffer of common shells and ttys,
/// leaving room for the marker template.
pub const MAX_SERIAL_CMD_BYTES: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Empty,
    TooLong,
    /// A carriage return or a line feed.
    Newline,
    /// A control character other than Tab.
    ControlChar,
    /// An unquoted `#`: the markers after it would be a comment.
    Comment,
    /// A trailing `&`: the command would run in the background.
    Background,
    /// A trailing `\`: the shell would wait for the next line.
    Continuation,
    /// A here-document (`<<`).
    Heredoc,
    /// A quote that is never closed: the shell would wait for the rest.
    UnterminatedQuote,
}

impl Reject {
    /// The reason as it is told to the AI.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Empty => "the command is empty",
            Self::TooLong => "the command is longer than the serial line limit",
            Self::Newline => "the command must be one line: no carriage return or line feed",
            Self::ControlChar => "the command contains a control character",
            Self::Comment => {
                "the command contains an unquoted # (a comment would swallow the end marker)"
            }
            Self::Background => "the command ends with & (a background job has no end to wait for)",
            Self::Continuation => {
                "the command ends with a backslash (the shell would wait for another line)"
            }
            Self::Heredoc => "the command contains a here-document (<<)",
            Self::UnterminatedQuote => "the command has a quote that is never closed",
        }
    }
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for Reject {}

/// Accept `command` or say why not. `max_bytes` is `MAX_SERIAL_CMD_BYTES` unless a
/// test says otherwise.
pub fn check(command: &str, max_bytes: usize) -> Result<(), Reject> {
    if command.trim().is_empty() {
        return Err(Reject::Empty);
    }
    if command.len() > max_bytes {
        return Err(Reject::TooLong);
    }
    for c in command.chars() {
        match c {
            '\r' | '\n' => return Err(Reject::Newline),
            '\t' => {}
            c if c.is_control() => return Err(Reject::ControlChar),
            _ => {}
        }
    }
    scan(command)
}

/// Walk the line the way a shell does: quotes and backslashes decide which
/// characters are plain text.
fn scan(command: &str) -> Result<(), Reject> {
    let (mut single, mut double, mut escaped) = (false, false, false);
    let chars: Vec<char> = command.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if !single => escaped = true,
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            '#' if !single && !double => return Err(Reject::Comment),
            '<' if !single && !double && is_heredoc(&chars, i) => return Err(Reject::Heredoc),
            _ => {}
        }
    }
    if single || double {
        return Err(Reject::UnterminatedQuote);
    }
    if escaped {
        return Err(Reject::Continuation);
    }
    if command.trim_end().ends_with('&') {
        return Err(Reject::Background);
    }
    Ok(())
}

/// `<<` that starts a here-document. `<<<` is a here-string on one line and is fine.
fn is_heredoc(chars: &[char], at: usize) -> bool {
    let before = at.checked_sub(1).map(|i| chars[i]);
    chars.get(at + 1) == Some(&'<') && chars.get(at + 2) != Some(&'<') && before != Some('<')
}
