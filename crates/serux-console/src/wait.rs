//! `wait_for`: wait for text on a console, or for it to go quiet (DESIGN.md 4.9.2,
//! T134). It reads and never writes (RL-01). A takeover ends it within the poll
//! interval, like a running command (RL-05).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use regex::Regex;
use serux_term::ansi::Stripper;
use serux_transport::ByteLink;
use tokio::sync::broadcast::error::RecvError;

/// Longest pattern the model may give, in characters (DESIGN.md 4.9.2).
pub const MAX_PATTERN_CHARS: usize = 256;

/// How often a takeover is looked for.
const POLL: Duration = Duration::from_millis(50);

/// Most text kept for the pattern and for the result. The newest is what matters.
const KEEP_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitFor {
    /// A regular expression that must match the end of what the console printed.
    Pattern(String),
    /// Nothing printed for this long.
    Quiet(Duration),
}

pub struct WaitRequest<'a> {
    pub what: WaitFor,
    /// Gives up after this long.
    pub timeout: Duration,
    /// What is on the screen now. A pattern that is already there matches at once.
    pub screen_tail: &'a str,
    pub takeover: Option<Arc<AtomicBool>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitEnd {
    Matched,
    Quiet,
    TimedOut,
    TakenOver,
    LinkClosed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waited {
    pub matched: bool,
    pub ended: WaitEnd,
    /// The newest text, for the model. Not redacted yet.
    pub output_tail: String,
    pub waited: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitError {
    /// The pattern is too long or is not a regular expression.
    BadPattern,
}

/// Wait on `link` as `request` says.
pub async fn wait_for(link: &dyn ByteLink, request: WaitRequest<'_>) -> Result<Waited, WaitError> {
    let pattern = match &request.what {
        WaitFor::Pattern(text) => Some(compile(text)?),
        WaitFor::Quiet(_) => None,
    };
    // Subscribe before looking at the screen, so nothing slips between the two.
    let mut rx = link.subscribe();
    let began = Instant::now();
    let deadline = began + request.timeout;
    let mut stripper = Stripper::new();
    let mut tail = request.screen_tail.to_owned();
    let mut last_output = began;
    let done = |ended, tail: &str| Waited {
        matched: matches!(ended, WaitEnd::Matched | WaitEnd::Quiet),
        ended,
        output_tail: newest(tail),
        waited: began.elapsed(),
    };
    if pattern.as_ref().is_some_and(|p| ends_with_match(p, &tail)) {
        return Ok(done(WaitEnd::Matched, &tail));
    }
    loop {
        if request
            .takeover
            .as_ref()
            .is_some_and(|f| f.load(Ordering::SeqCst))
        {
            return Ok(done(WaitEnd::TakenOver, &tail));
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(done(WaitEnd::TimedOut, &tail));
        }
        if let WaitFor::Quiet(quiet) = &request.what {
            if now.duration_since(last_output) >= *quiet {
                return Ok(done(WaitEnd::Quiet, &tail));
            }
        }
        let wake = (now + POLL).min(deadline);
        match tokio::time::timeout_at(wake.into(), rx.recv()).await {
            Ok(Ok(chunk)) => {
                last_output = Instant::now();
                let text = stripper.strip(&chunk.bytes);
                tail.push_str(&String::from_utf8_lossy(&text));
                tail = newest(&tail);
                if pattern.as_ref().is_some_and(|p| ends_with_match(p, &tail)) {
                    return Ok(done(WaitEnd::Matched, &tail));
                }
            }
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) => return Ok(done(WaitEnd::LinkClosed, &tail)),
            Err(_) => {}
        }
    }
}

fn compile(text: &str) -> Result<Regex, WaitError> {
    if text.chars().count() > MAX_PATTERN_CHARS {
        return Err(WaitError::BadPattern);
    }
    Regex::new(text).map_err(|_| WaitError::BadPattern)
}

/// The pattern matches somewhere in the last line, or in the text as a whole when a
/// multi-line pattern was given. Prompts are unfinished lines, so the last line is
/// what usually matters.
fn ends_with_match(pattern: &Regex, tail: &str) -> bool {
    let last = tail.rsplit('\n').next().unwrap_or_default();
    pattern.is_match(last) || pattern.is_match(tail)
}

/// The last `KEEP_BYTES` of `text`, cut at a character boundary.
fn newest(text: &str) -> String {
    if text.len() <= KEEP_BYTES {
        return text.to_owned();
    }
    let mut from = text.len() - KEEP_BYTES;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text[from..].to_owned()
}
