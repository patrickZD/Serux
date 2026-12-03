//! Display copy of exec output for the mirror strip (DESIGN.md 3.1.20, AC-212, AC-213).
//!
//! The feed only forwards what `record_exec` already recorded. It never writes a file and never
//! fails the action: a missing or broken window means nothing is shown (RL-06, RL-16).

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serux_types::frame::Stream;

/// The window event of the mirror strip.
pub const MIRROR_EVENT: &str = "ai-exec-output";
/// At most one event per action in this time (`<MIRROR_LATENCY_MS>`, DESIGN.md 3.1.20).
pub const MIRROR_LATENCY: Duration = Duration::from_millis(200);
/// What is held between two events. The oldest text goes first; only the display loses it.
pub const MIRROR_PENDING_BYTES: usize = 64 * 1024;

const MARKER_HEAD: &str = "<SRX_SUDO_";
/// A marker is `<SRX_SUDO_` plus a nonce plus `>`; a longer open tail is ordinary text.
const MARKER_LONGEST: usize = 64;

/// What the window gets (camelCase on the wire, DESIGN.md 3.1.20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorEvent {
    pub connection_id: String,
    pub action_id: String,
    /// The model's id of the call that asked for this action; the chat row of that call is
    /// the row of the strip. Empty when the action was not registered with `guard`.
    pub call_id: String,
    pub conversation_id: String,
    /// `stdout` or `stderr`.
    pub stream: String,
    pub text: String,
}

/// `text` without the complete sudo prompt markers (`<SRX_SUDO_nonce>`), which only this action
/// knows and the window must not see (DESIGN.md 3.1.20).
fn strip_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(MARKER_HEAD) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        match from.find('>') {
            Some(end) if end <= MARKER_LONGEST => rest = &from[end + 1..],
            _ => {
                out.push_str(&from[..MARKER_HEAD.len()]);
                rest = &from[MARKER_HEAD.len()..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where a marker that may still be arriving starts at the end of `text`, if one does.
fn open_marker_at(text: &str) -> Option<usize> {
    let at = text.rfind('<')?;
    let tail = &text[at..];
    let possible = if tail.len() < MARKER_HEAD.len() {
        MARKER_HEAD.starts_with(tail)
    } else {
        tail.starts_with(MARKER_HEAD) && !tail.contains('>') && tail.len() <= MARKER_LONGEST
    };
    possible.then_some(at)
}

/// How many bytes at the end of `bytes` are the start of a character that is not complete yet.
fn incomplete_utf8_tail(bytes: &[u8]) -> usize {
    let Err(error) = std::str::from_utf8(bytes) else {
        return 0;
    };
    if error.error_len().is_some() {
        return 0;
    }
    bytes.len() - error.valid_up_to()
}

/// Cuts `bytes` to its newest `cap` bytes.
fn cap_front(bytes: &mut Vec<u8>, cap: usize) {
    if bytes.len() > cap {
        bytes.drain(..bytes.len() - cap);
    }
}

/// What is held for one action between two events.
struct Held {
    call: String,
    connection: String,
    conversation: String,
    stream: Stream,
    bytes: Vec<u8>,
    last_sent: Option<Instant>,
}

impl Held {
    /// The text that can go out now. Unless `last`, the start of a character or of a marker
    /// that is still arriving stays held.
    fn take_text(&mut self, last: bool) -> String {
        let keep = if last {
            0
        } else {
            incomplete_utf8_tail(&self.bytes)
        };
        let split = self.bytes.len() - keep;
        let mut text = strip_markers(&String::from_utf8_lossy(&self.bytes[..split]));
        let mut held: Vec<u8> = self.bytes[split..].to_vec();
        if !last {
            if let Some(at) = open_marker_at(&text) {
                let mut tail = text.split_off(at).into_bytes();
                tail.append(&mut held);
                held = tail;
            }
        }
        self.bytes = held;
        text
    }

    fn event(&self, action: &str, text: String) -> MirrorEvent {
        let stream = match self.stream {
            Stream::Stdout => "stdout",
            Stream::Stderr => "stderr",
        };
        MirrorEvent {
            connection_id: self.connection.clone(),
            action_id: action.to_owned(),
            call_id: self.call.clone(),
            conversation_id: self.conversation.clone(),
            stream: stream.to_owned(),
            text,
        }
    }

    /// Takes the held text as an event; `None` when nothing is left to show.
    fn flush(&mut self, action: &str, last: bool) -> Option<MirrorEvent> {
        let text = self.take_text(last);
        (!text.is_empty()).then(|| self.event(action, text))
    }
}

type Sink = Arc<dyn Fn(MirrorEvent) + Send + Sync>;

/// Forwards exec output to the window, at most one event per action every `MIRROR_LATENCY`.
pub struct MirrorFeed {
    sink: Option<Sink>,
    held: Mutex<HashMap<String, Held>>,
    /// The call of each action that is registered, until it finishes.
    calls: Mutex<HashMap<String, String>>,
}

impl MirrorFeed {
    pub fn new(sink: Sink) -> Self {
        Self {
            sink: Some(sink),
            held: Mutex::default(),
            calls: Mutex::default(),
        }
    }

    /// A feed with no window behind it: everything is dropped.
    pub fn silent() -> Self {
        Self {
            sink: None,
            held: Mutex::default(),
            calls: Mutex::default(),
        }
    }

    fn deliver(&self, events: Vec<MirrorEvent>) {
        let Some(sink) = &self.sink else {
            return;
        };
        for event in events {
            // A sink that fails must not reach the action (RL-06).
            let _ = catch_unwind(AssertUnwindSafe(|| sink(event)));
        }
    }

    /// One chunk of output of the action. `now` is passed in so tests need no clock.
    pub fn push(
        &self,
        connection: &str,
        action: &str,
        conversation: &str,
        stream: Stream,
        bytes: &[u8],
        now: Instant,
    ) {
        if self.sink.is_none() {
            return;
        }
        let mut out = Vec::new();
        {
            let call = self
                .calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(action)
                .cloned()
                .unwrap_or_default();
            let mut map = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            let held = map.entry(action.to_owned()).or_insert_with(|| Held {
                call,
                connection: connection.to_owned(),
                conversation: conversation.to_owned(),
                stream,
                bytes: Vec::new(),
                last_sent: None,
            });
            if held.stream != stream {
                out.extend(held.flush(action, true));
                held.stream = stream;
            }
            held.bytes.extend_from_slice(bytes);
            cap_front(&mut held.bytes, MIRROR_PENDING_BYTES);
            let due = held
                .last_sent
                .is_none_or(|at| now.saturating_duration_since(at) >= MIRROR_LATENCY);
            if due {
                let event = held.flush(action, false);
                if event.is_some() {
                    held.last_sent = Some(now);
                }
                out.extend(event);
            }
        }
        self.deliver(out);
    }

    /// The action is over: what is still held goes out, and the action is forgotten.
    pub fn finish(&self, action: &str) {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(action);
        let last = {
            let mut map = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            map.remove(action)
                .and_then(|mut held| held.flush(action, true))
        };
        self.deliver(last.into_iter().collect());
    }

    /// Calls `finish` when dropped, so a cancelled or failed action does not leave text behind.
    pub fn guard<'a>(&'a self, action: &str, call: &str) -> MirrorGuard<'a> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(action.to_owned(), call.to_owned());
        MirrorGuard {
            feed: self,
            action: action.to_owned(),
        }
    }
}

pub struct MirrorGuard<'a> {
    feed: &'a MirrorFeed,
    action: String,
}

impl Drop for MirrorGuard<'_> {
    fn drop(&mut self) {
        self.feed.finish(&self.action);
    }
}

#[cfg(test)]
#[path = "exec_mirror_tests.rs"]
mod tests;
