//! Terminal sessions wiring (T19, DESIGN.md 4.14, 4.15, ADR-0013).
//!
//! The Tauri commands here hold no business logic. In v0.1 each open terminal
//! is a `MemLink` with a fake console. Its bytes go to the WebView through a
//! channel in `UI_FLUSH_MS` batches, and input and resize come back through
//! commands. A real serial or SSH link slots in behind `ByteLink` later without
//! changing what the UI speaks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serux_console::{
    ConsoleState, Denied, Holder, Profile, SentinelFold, StateMachine, TakeoverFlag, WriteLease,
};
use serux_term::encoding::{DisplayFilter, View};
use serux_term::line_log::Charset;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{Batcher, ByteLink, LinkError, MemLink, UI_FLUSH_MS};
use serux_types::secret::WriteBytes;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::backlog::Ring;
use crate::screen_stream::{Screen, Sink, WindowGone};
use crate::term_model::TermModel;
use tauri::{command, Emitter, State};
use time::OffsetDateTime;

#[path = "terminal_exec.rs"]
mod exec;
pub(crate) use exec::{KeysError, KeysRun, LoginFail, LoginTry, SudoSource, TermError, TermRun};

#[cfg(test)]
#[path = "terminal_keys_tests.rs"]
mod keys_tests;

#[cfg(test)]
#[path = "terminal_login_tests.rs"]
mod login_tests;

/// How often the stream loop looks at its stop flag while the port is silent.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Largest single IPC message. At the 2 MB/s target a 16 ms interval holds
/// about 32 KB, so this only bites after a stall.
/// How many rows from the bottom of the screen are searched for a login prompt.
const LOGIN_SCAN_LINES: usize = 20;

const MAX_BATCH_BYTES: usize = 256 * 1024;

/// Bytes of the time header in front of every batch sent to the UI.
pub const FRAME_HEADER_LEN: usize = 8;

/// One batch as the UI reads it: the host time of its first received chunk as
/// milliseconds since the Unix epoch (u64, big endian), then the display bytes.
/// The UI uses the time for the per-line timestamp column (F-SER-05). A time
/// before the epoch is sent as 0.
pub fn encode_frame(first_ts: OffsetDateTime, payload: &[u8]) -> Vec<u8> {
    let millis = first_ts.unix_timestamp_nanos().div_euclid(1_000_000);
    // A clock before 1970 is a broken clock. The column shows nothing useful
    // for it, so it is sent as 0 instead of wrapping around.
    let millis = u64::try_from(millis).unwrap_or(0);
    let mut frame = Vec::with_capacity(FRAME_HEADER_LEN + payload.len());
    frame.extend_from_slice(&millis.to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

/// Head of the sudo prompt marker, which is stripped by shape: the marker only
/// exists while the AI's own rewritten command runs (AC-181).
const SUDO_MARKER_HEAD: &[u8] = b"<SRX_SUDO_";
/// The two sentinel heads. These are stripped only with a nonce this window
/// wrote, so a program printing a marker-shaped line still shows it.
const BEGIN_HEAD: &[u8] = b"__SRX_B_";
const END_HEAD: &[u8] = b"__SRX_E_";
/// Longest whole marker: a head, a nonce of up to 64 bytes and a short tail.
const MARKER_LONGEST: usize = 96;
/// How many nonces to remember. A new command adds one; the display task may
/// still be a few frames behind when the next one starts.
const MARKER_NONCES_KEPT: usize = 16;

/// What a byte slice holds at its start.
enum MarkerTail {
    /// A whole marker, this many bytes long.
    Whole(usize),
    /// The start of a marker, but too short to tell what it is yet.
    Incomplete,
    /// No marker of ours starts here.
    NotOne,
}

/// The end of a marker of ours that starts `tail`, or that it is not one.
fn marker_end(tail: &[u8], nonces: &[Vec<u8>]) -> MarkerTail {
    // The sudo prompt is ours whatever its nonce: only our rewritten command
    // prints it. It ends in `>`.
    if SUDO_MARKER_HEAD.starts_with(tail) {
        return MarkerTail::Incomplete;
    }
    if let Some(body) = tail.strip_prefix(SUDO_MARKER_HEAD) {
        let limit = body.len().min(MARKER_LONGEST);
        if let Some(pos) = body[..limit].iter().position(|&b| b == b'>') {
            return MarkerTail::Whole(SUDO_MARKER_HEAD.len() + pos + 1);
        }
        return if body.len() < MARKER_LONGEST {
            MarkerTail::Incomplete
        } else {
            MarkerTail::NotOne
        };
    }
    // A sentinel marker, only with a nonce this window wrote.
    if BEGIN_HEAD.starts_with(tail) || END_HEAD.starts_with(tail) {
        return MarkerTail::Incomplete;
    }
    for head in [BEGIN_HEAD, END_HEAD] {
        let Some(body) = tail.strip_prefix(head) else {
            continue;
        };
        let limit = body.len().min(MARKER_LONGEST);
        let Some(pos) = body[..limit].windows(2).position(|w| w == b"__") else {
            // No end yet: hold it only while it can still be one of ours.
            return if body.len() < MARKER_LONGEST && could_be_nonce(body, nonces) {
                MarkerTail::Incomplete
            } else {
                MarkerTail::NotOne
            };
        };
        let inner = &body[..pos];
        let ours = if head == BEGIN_HEAD {
            nonces.iter().any(|n| n == inner)
        } else {
            // `__SRX_E_<nonce>_<digits>__`: the nonce has no underscore.
            match inner.iter().position(|&b| b == b'_') {
                Some(u) => {
                    nonces.iter().any(|n| n == &inner[..u])
                        && inner.len() > u + 1
                        && inner[u + 1..].iter().all(u8::is_ascii_digit)
                }
                None => false,
            }
        };
        return if ours {
            MarkerTail::Whole(head.len() + pos + 2)
        } else {
            MarkerTail::NotOne
        };
    }
    MarkerTail::NotOne
}

/// Whether `part` can still become one of `nonces` with more bytes.
fn could_be_nonce(part: &[u8], nonces: &[Vec<u8>]) -> bool {
    nonces
        .iter()
        .any(|n| n.starts_with(part) || part.starts_with(n.as_slice()))
}

/// Keeps Serux's own markers off the screen across chunk boundaries. The fold
/// removes them while an action runs; this is the backstop that makes a leak
/// impossible when the fold misses the echo. Display only: the link and the
/// record keep the raw bytes (RL-16), and a marker of another nonce is device
/// output and is shown as it is (AC-181).
#[derive(Default)]
struct MarkerStripper {
    /// A tail that may still become a marker once more bytes arrive.
    pending: Vec<u8>,
    /// The nonces of the sentinels this window wrote, oldest first.
    nonces: Vec<Vec<u8>>,
}

impl MarkerStripper {
    /// Remember the nonce of the command now running, so its markers are hidden
    /// even after the fold is done.
    fn set_nonce(&mut self, nonce: &str) {
        let nonce = nonce.as_bytes().to_vec();
        if !self.nonces.contains(&nonce) {
            self.nonces.push(nonce);
            if self.nonces.len() > MARKER_NONCES_KEPT {
                self.nonces.remove(0);
            }
        }
    }

    fn strip(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut data = std::mem::take(&mut self.pending);
        data.extend_from_slice(bytes);
        let mut out = Vec::with_capacity(data.len());
        let mut i = 0;
        while i < data.len() {
            match marker_end(&data[i..], &self.nonces) {
                MarkerTail::Whole(len) => i += len,
                MarkerTail::Incomplete => {
                    self.pending.extend_from_slice(&data[i..]);
                    return out;
                }
                MarkerTail::NotOne => {
                    out.push(data[i]);
                    i += 1;
                }
            }
        }
        out
    }
}

/// What ends a link. Each kind has its own way (a serial port is closed, an SSH
/// channel is closed asynchronously, a `MemLink` is disconnected), so the one
/// that opened the link hands the way in.
pub type Closer = Box<dyn FnOnce() + Send>;

/// One terminal that the UI has open.
pub struct Session {
    link: Arc<dyn ByteLink>,
    /// Taken on the first close, so a link is closed once however many paths
    /// (replace, late close, shutdown) reach for it.
    closer: Mutex<Option<Closer>>,
    stop: Arc<AtomicBool>,
    /// Which registration this is. A later open of the same id gets a new
    /// token, so a close that arrives late can tell it is for an older session.
    token: u64,
    /// How received bytes are shown. Display only: the link and its record
    /// keep the raw bytes (RL-16).
    filter: Mutex<DisplayFilter>,
    /// The way to the window, and the bytes it missed while it was away. Set
    /// when the stream starts; a window that reloads is attached to it again.
    screen: Mutex<Option<Arc<Screen>>>,
    /// The backend's own line log and screen of this connection (T62). It
    /// follows the window's size and view; set once the connection is open.
    model: Mutex<Option<Arc<TermModel>>>,
    /// What the console is doing, read from its output and from what the person
    /// types (DESIGN.md 4.6.3). Not from anything a model said (RL-04).
    console: Mutex<StateMachine>,
    opened: Instant,
    /// Who may write to this connection (DESIGN.md 4.7.4).
    lease: Mutex<WriteLease>,
    /// What the AI holder is running, for the banner.
    ai_run: Mutex<Option<AiRun>>,
    /// Folds the wrapped line and the markers of an AI command out of what the window
    /// shows (AC-181). Only while an action runs; the record is never touched.
    fold: Mutex<Option<SentinelFold>>,
    /// Keeps Serux's own markers off the screen even when the fold misses them.
    strip: Mutex<MarkerStripper>,
    /// The console profile this session reads its output with.
    profile: Profile,
}

/// The command an AI action runs and when it began.
struct AiRun {
    command: String,
    since: Instant,
}

/// What happened to a key of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputOutcome {
    Sent,
    /// The AI or the system holds the connection; nothing was sent.
    Rejected(Holder),
}

/// Why the AI did not get the lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseError {
    NoSession,
    Denied(Denied),
}

/// The lease as the window shows it (the banner and its button). camelCase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseView {
    /// `user`, `ai_action` or `system`.
    pub holder: &'static str,
    pub action_id: Option<String>,
    pub command: Option<String>,
    pub elapsed_ms: Option<u64>,
    pub reason: Option<String>,
}

impl Session {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.opened.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Show the state machine what the device sent. The raw bytes, before any
    /// display filter.
    pub fn note_output(&self, bytes: &[u8]) {
        let now = self.now_ms();
        self.console
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .feed(bytes, now);
    }

    /// Show the state machine what the person typed. Called before the bytes are
    /// written, so it knows before the echo comes back.
    fn note_input(&self, bytes: &[u8]) {
        self.console
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .user_input(bytes);
    }

    /// How long until the person has stopped typing, so that the AI may write
    /// (0 when they have).
    pub fn typing_quiet_in_ms(&self) -> u64 {
        let now = self.now_ms();
        self.lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .typing_quiet_in_ms(now)
    }

    /// The classifications of the console profile this session reads with. They
    /// only raise a risk (RL-14).
    pub fn classify_rules(&self) -> &[serux_policy::ProfileRule] {
        self.profile.classify_rules()
    }

    /// Id of the console profile this session reads with.
    pub fn profile_id(&self) -> &str {
        &self.profile.id
    }

    /// The console state now (`shell_idle`, `shell_dirty`, `busy`, ...).
    pub fn console_state(&self) -> ConsoleState {
        self.console
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .state()
    }

    /// Whether the last `LOGIN_SCAN_LINES` rows of the screen end in a login
    /// prompt that nothing has answered: a `login:` line with no shell prompt after
    /// it. Boot noise printed after the prompt hides it from the state machine,
    /// which only reads the last line, but not from the screen.
    pub(crate) fn screen_shows_login_prompt(&self) -> bool {
        let Some(model) = self.model() else {
            return false;
        };
        let text = model.screen_text();
        let lines: Vec<&str> = text.lines().collect();
        let from = lines.len().saturating_sub(LOGIN_SCAN_LINES);
        let mut open = false;
        for line in &lines[from..] {
            let line = line.trim_end();
            if line.contains("login:") {
                open = true;
            } else if self.profile.is_prompt(&format!("{line} ")) {
                // The screen text has its trailing blanks cut, and the profile's
                // prompt pattern ends in one.
                open = false;
            }
        }
        open
    }

    fn model(&self) -> Option<Arc<TermModel>> {
        self.model
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Stop the stream and close the link, once.
    fn shut(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let closer = self
            .closer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(close) = closer {
            close();
        }
    }

    /// What the window shows for received `bytes`: the display filter, then the
    /// fold of an AI command if one is on. A hex dump is not folded: it does not
    /// read as text. Serux's own markers are always stripped, so none of them
    /// reaches xterm.js (AC-181).
    fn show(&self, bytes: &[u8]) -> Vec<u8> {
        let (shown, text) = {
            let mut filter = self.filter.lock().unwrap_or_else(PoisonError::into_inner);
            (filter.apply(bytes), matches!(filter.view(), View::Text(_)))
        };
        let mut fold = self.fold.lock().unwrap_or_else(PoisonError::into_inner);
        let folded = match fold.as_mut() {
            Some(f) if text => {
                let result = f.apply(&shown);
                // The fold saw the end marker or was finished by end_fold: the
                // display task has caught up with the execution task and the
                // fold can be dropped.
                if f.is_done() {
                    *fold = None;
                }
                result
            }
            _ => shown,
        };
        if !text {
            // A hex dump is shown as it is: nothing of Serux's is in it, and a
            // marker-shaped run of bytes is data there, not a marker.
            return folded;
        }
        self.strip
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .strip(&folded)
    }

    /// Start folding the wrapped line and markers of `command`, which the AI is
    /// about to run with `nonce`. `false` when the nonce cannot be used: nothing is
    /// folded and the window shows everything.
    pub fn begin_fold(&self, command: &str, typed: &str, nonce: &str) -> bool {
        let started = clock_label(OffsetDateTime::now_utc());
        self.begin_fold_at(command, typed, nonce, Some(&started))
    }

    /// Like `begin_fold`, with the time shown in the tag given by the caller, so a test
    /// can fix it. `None` draws the plain `[AI]` tag.
    pub fn begin_fold_at(
        &self,
        command: &str,
        typed: &str,
        nonce: &str,
        started: Option<&str>,
    ) -> bool {
        let mut guard = self.fold.lock().unwrap_or_else(PoisonError::into_inner);
        // When the display task has not caught up, the previous fold's markers
        // may still be in the byte stream. Pass its nonce so the new fold can
        // suppress stale markers instead of showing them.
        let stale: Vec<String> = guard
            .as_ref()
            .map(|f| {
                String::from_utf8(f.nonce().to_vec())
                    .ok()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
        let Ok(fold) =
            SentinelFold::with_echo_and_stale(&self.profile, command, typed, nonce, &stale)
        else {
            return false;
        };
        let fold = match started {
            Some(label) => fold.with_start_time(label),
            None => fold,
        };
        // The display backstop hides this nonce's sentinels even after the fold
        // is done and dropped, so nothing of ours reaches the screen.
        self.strip
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_nonce(nonce);
        *guard = Some(fold);
        true
    }

    /// The action is over. The fold stays alive so the display task can still
    /// process queued bytes through it — `show` removes the fold once
    /// `is_done()` returns true (the end marker was seen) or the next
    /// `begin_fold` replaces it. Returns empty: the held bytes stay in the fold
    /// and are processed when the display task catches up.
    pub fn end_fold(&self) -> Vec<u8> {
        // Do not call finish() here: it would set phase=Off and let pending
        // end-marker bytes in the batcher pass through unfolded (race).
        Vec::new()
    }
}

/// Beijing time (UTC+8), the zone the audit and the agent's clock use, so the tag and the
/// record agree. `hh:mm:ss`, no date: the tag is read next to the command it marks.
fn clock_label(at: OffsetDateTime) -> String {
    let local = at.to_offset(time::UtcOffset::from_hms(8, 0, 0).unwrap_or(time::UtcOffset::UTC));
    format!(
        "{:02}:{:02}:{:02}",
        local.hour(),
        local.minute(),
        local.second()
    )
}

/// Registry of open sessions, kept in Tauri `State`.
#[derive(Default)]
pub struct Sessions {
    inner: Mutex<HashMap<String, Arc<Session>>>,
    next_token: AtomicU64,
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn get(&self, id: &str) -> Option<Arc<Session>> {
        self.lock().get(id).cloned()
    }

    /// Put `link` under `id`. A session already open for this id is stopped and
    /// closed first: the UI effect runs twice in React StrictMode, so a second
    /// open must not fail (Prove-It, 2026-11-18). Only the id "" is refused.
    pub fn attach(
        &self,
        id: &str,
        link: Arc<dyn ByteLink>,
        closer: Closer,
    ) -> Result<Arc<AtomicBool>, TerminalError> {
        if id.is_empty() {
            return Err(TerminalError::new("connection_id must not be empty"));
        }
        // The built-in profile is part of the binary; failing to load is a bug.
        let profile = Profile::linux_posix()
            .map_err(|e| TerminalError::new(format!("built-in console profile: {e}")))?;
        let stop = Arc::new(AtomicBool::new(false));
        // Replace under one lock, so no stream of the old session can outlive
        // the new one and overwrite its bytes.
        let mut map = self.lock();
        if let Some(previous) = map.remove(id) {
            previous.shut();
        }
        map.insert(
            id.to_owned(),
            Arc::new(Session {
                link,
                closer: Mutex::new(Some(closer)),
                stop: stop.clone(),
                token: self.next_token.fetch_add(1, Ordering::Relaxed),
                filter: Mutex::new(DisplayFilter::new(View::Text(Charset::Utf8))),
                screen: Mutex::new(None),
                model: Mutex::new(None),
                console: Mutex::new(StateMachine::new(profile.clone())),
                opened: Instant::now(),
                lease: Mutex::new(WriteLease::new()),
                ai_run: Mutex::new(None),
                fold: Mutex::new(None),
                strip: Mutex::new(MarkerStripper::default()),
                profile,
            }),
        );
        Ok(stop)
    }

    /// Register the demo session: a `MemLink` with a fake console. It goes away
    /// with the real sessions in T35e.
    fn register(&self, id: &str) -> Result<(Arc<MemLink>, Arc<AtomicBool>), TerminalError> {
        let link = MemLink::new(ConsoleMode::Echo);
        let closing = Arc::clone(&link);
        let stop = self.attach(id, link.clone(), Box::new(move || closing.disconnect()))?;
        Ok((link, stop))
    }

    pub(crate) fn write_input(
        &self,
        id: &str,
        bytes: Vec<u8>,
    ) -> Result<InputOutcome, TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        let now = session.now_ms();
        let allowed = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .user_key(now);
        if let Err(holder) = allowed {
            // The AI or the system holds the connection: the key is not sent.
            return Ok(InputOutcome::Rejected(holder));
        }
        // Typed input is plain. Credentials never come through here: they go
        // from the keyring to the link as `WriteBytes::Secret` (RL-03).
        session.note_input(&bytes);
        session.link.write(WriteBytes::Plain(bytes))?;
        Ok(InputOutcome::Sent)
    }

    /// The AI asks to write to `id` for `action_id` running `command`. Granted only
    /// when the person holds it, the console is idle and the person has stopped
    /// typing. The flag it returns is set by a takeover.
    pub fn acquire_ai(
        &self,
        id: &str,
        action_id: &str,
        command: &str,
    ) -> Result<TakeoverFlag, LeaseError> {
        let session = self.get(id).ok_or(LeaseError::NoSession)?;
        let (state, now) = (session.console_state(), session.now_ms());
        let flag = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .acquire_ai(action_id, state, now)
            .map_err(LeaseError::Denied)?;
        *session
            .ai_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(AiRun {
            command: command.to_owned(),
            since: Instant::now(),
        });
        Ok(flag)
    }

    /// As `acquire_ai`, for keys: no shell prompt is needed, only that the person
    /// holds the lease and has stopped typing. `label` is what the banner shows.
    pub fn acquire_ai_keys(
        &self,
        id: &str,
        action_id: &str,
        label: &str,
    ) -> Result<TakeoverFlag, LeaseError> {
        let session = self.get(id).ok_or(LeaseError::NoSession)?;
        let now = session.now_ms();
        let flag = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .acquire_ai_keys(action_id, now)
            .map_err(LeaseError::Denied)?;
        *session
            .ai_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(AiRun {
            command: label.to_owned(),
            since: Instant::now(),
        });
        Ok(flag)
    }

    /// The action ended, timed out or was cancelled. Only its own holder lets go.
    pub fn release_ai(&self, id: &str, action_id: &str) -> bool {
        let Some(session) = self.get(id) else {
            return false;
        };
        let released = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release_ai(action_id);
        if released {
            *session
                .ai_run
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
        released
    }

    /// The person takes the connection back now, and optionally sends Ctrl-C. It
    /// needs nobody's answer: not the Agent loop, not the model (RL-05). Returns
    /// whether someone else held it.
    pub fn takeover(&self, id: &str, send_interrupt: bool) -> Result<bool, TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        let displaced = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .takeover();
        *session
            .ai_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        let Some(holder) = displaced else {
            return Ok(false);
        };
        // The person asked for the interrupt, so it only goes when an action ran.
        if send_interrupt && matches!(holder, Holder::AiAction(_)) {
            session.link.write(WriteBytes::Plain(vec![0x03]))?;
        }
        Ok(true)
    }

    /// The console state of `id`, or `None` for a connection that is not open.
    pub fn state_of(&self, id: &str) -> Option<ConsoleState> {
        Some(self.get(id)?.console_state())
    }

    /// The link of `id`, for `wait_for` to subscribe to. It is the whole link, so
    /// it can also write; the one caller reads only (RL-01), and a test of
    /// `wait_for` on a fake console checks that nothing reaches the device.
    pub fn wait_link(&self, id: &str) -> Option<Arc<dyn ByteLink>> {
        Some(Arc::clone(&self.get(id)?.link))
    }

    /// What the banner shows for `id`, or `None` for a connection that is not open.
    pub fn lease_view(&self, id: &str) -> Option<LeaseView> {
        let session = self.get(id)?;
        let holder = session
            .lease
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .holder()
            .clone();
        let run = session
            .ai_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Some(match holder {
            Holder::User => LeaseView {
                holder: "user",
                action_id: None,
                command: None,
                elapsed_ms: None,
                reason: None,
            },
            Holder::AiAction(action_id) => LeaseView {
                holder: "ai_action",
                action_id: Some(action_id),
                command: run.as_ref().map(|r| r.command.clone()),
                elapsed_ms: run
                    .as_ref()
                    .map(|r| u64::try_from(r.since.elapsed().as_millis()).unwrap_or(u64::MAX)),
                reason: None,
            },
            Holder::System(reason) => LeaseView {
                holder: "system",
                action_id: None,
                command: None,
                elapsed_ms: None,
                reason: Some(reason),
            },
        })
    }

    /// Switch how this session's received bytes are shown from now on.
    fn set_view(&self, id: &str, request: ViewRequest) -> Result<(), TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        session
            .filter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_view(request.into());
        // The model reads the same charset the window shows from now on.
        if let Some(model) = session.model() {
            model.set_view(request.into());
        }
        Ok(())
    }

    /// Tie the connection's model to its session, so a resize or a view
    /// switch reaches it. An unknown id is ignored: the connection is gone.
    pub fn bind_model(&self, id: &str, model: Arc<TermModel>) {
        if let Some(session) = self.get(id) {
            *session.model.lock().unwrap_or_else(PoisonError::into_inner) = Some(model);
        }
    }

    /// The display bytes for a chunk received on this session. The stream loop
    /// holds the `Session` itself, so only tests look a session up by id.
    #[cfg(test)]
    fn show(&self, id: &str, bytes: &[u8]) -> Result<Vec<u8>, TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        Ok(session.show(bytes))
    }

    fn check_resize(&self, id: &str, rows: u16, cols: u16) -> Result<(), TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        if rows == 0 || cols == 0 {
            return Err(TerminalError::new("rows and cols must be at least 1"));
        }
        // The model's screen follows the window; the size was checked above.
        if let Some(model) = session.model() {
            model
                .resize(rows, cols)
                .map_err(|e| TerminalError::new(e.to_string()))?;
        }
        Ok(())
    }

    /// Close whatever is registered under `id`. Used by tests; the command goes
    /// through `remove_if_current` so a late close cannot end a newer session.
    #[cfg(test)]
    fn remove(&self, id: &str) {
        let removed = self.lock().remove(id);
        if let Some(session) = removed {
            session.shut();
        }
    }

    /// The token of the session currently registered under `id`.
    pub(crate) fn token_of(&self, id: &str) -> Option<u64> {
        self.get(id).map(|s| s.token)
    }

    /// Close the session only if it is still the one `token` was issued for.
    /// A close from an older open must not end the newer one.
    pub(crate) fn remove_if_current(&self, id: &str, token: u64) {
        let mut map = self.lock();
        if map.get(id).is_some_and(|s| s.token == token) {
            if let Some(session) = map.remove(id) {
                session.shut();
            }
        }
    }
}

/// The charset names the UI sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CharsetRequest {
    Utf8,
    Gbk,
}

/// A view the UI asks for: `{"kind":"text","charset":"gbk"}` or `{"kind":"hex"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ViewRequest {
    Text { charset: CharsetRequest },
    Hex,
}

impl ViewRequest {
    pub fn text(charset: CharsetRequest) -> Self {
        Self::Text { charset }
    }
    pub fn hex() -> Self {
        Self::Hex
    }
}

impl From<ViewRequest> for View {
    fn from(v: ViewRequest) -> Self {
        match v {
            ViewRequest::Text {
                charset: CharsetRequest::Utf8,
            } => View::Text(Charset::Utf8),
            ViewRequest::Text {
                charset: CharsetRequest::Gbk,
            } => View::Text(Charset::Gbk),
            ViewRequest::Hex => View::Hex,
        }
    }
}

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize)]
pub struct TerminalError {
    message: String,
}

impl TerminalError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<LinkError> for TerminalError {
    fn from(e: LinkError) -> Self {
        Self::new(e.to_string())
    }
}

/// A Tauri channel as a way to a window: each batch goes out as a frame that
/// starts with the host time of its first chunk (F-SER-05). Raw body skips JSON,
/// the same path the T9 benchmark measured.
pub struct ChannelSink(pub Channel<InvokeResponseBody>);

impl Sink for ChannelSink {
    fn send(&self, ts: OffsetDateTime, display_bytes: &[u8]) -> Result<(), WindowGone> {
        self.0
            .send(InvokeResponseBody::Raw(encode_frame(ts, display_bytes)))
            .map_err(|_| WindowGone)
    }
}

/// Send what `batcher` receives to the window in `UI_FLUSH_MS` frames. The loop
/// owns the connection's receiver for the connection's whole life: it does not
/// end when the window goes away, because the window may only be reloading. It
/// ends when `stop` is set or the link ends (RL-05: a slow window never slows
/// the link or the recording, which have their own receivers).
///
/// The `Screen` it feeds is stored on the session, so `session_reattach` can
/// find it and bring a new window up to date.
pub fn stream_to_ui(
    batcher: Batcher,
    session: Option<Arc<Session>>,
    stop: Arc<AtomicBool>,
    on_data: Channel<InvokeResponseBody>,
) {
    stream_to_sink(batcher, session, stop, Arc::new(ChannelSink(on_data)));
}

/// `stream_to_ui` for any way to a window. Tests give it a sink they can read.
pub fn stream_to_sink(
    mut batcher: Batcher,
    session: Option<Arc<Session>>,
    stop: Arc<AtomicBool>,
    sink: Arc<dyn Sink>,
) {
    let screen = Arc::new(Screen::new(sink, Ring::default()));
    if let Some(s) = &session {
        *s.screen.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&screen));
    }
    tauri::async_runtime::spawn(async move {
        let interval = Duration::from_millis(UI_FLUSH_MS);
        while !stop.load(Ordering::Relaxed) {
            // Wait for the first byte, not for a fixed interval: a single echoed
            // key is shown the moment it arrives. The wait wakes up now and then
            // so a stop request is seen even on a silent port.
            if tokio::time::timeout(STOP_CHECK, batcher.ready())
                .await
                .is_err()
            {
                continue;
            }
            let batch = batcher.take(MAX_BATCH_BYTES);
            if let Some(s) = &session {
                s.note_output(&batch.bytes);
            }
            let shown = match &session {
                Some(s) => s.show(&batch.bytes),
                None => batch.bytes.clone(),
            };
            screen.deliver(&batch, &shown);
            if batch.closed {
                break;
            }
            // At most one batch per interval while data keeps coming, which is
            // what keeps 2 MB/s from flooding the window (ADR-0001).
            tokio::time::sleep(interval).await;
        }
        screen.stop();
    });
}

/// Attach the current window to a connection that is still open: replay what it
/// missed, then go live (DESIGN.md 4.14.3). The window before it is dropped.
/// Returns whether the history was cut short, so the window can say so.
#[command]
pub async fn session_reattach(
    connection_id: String,
    on_data: Channel<InvokeResponseBody>,
    sessions: State<'_, Sessions>,
) -> Result<bool, TerminalError> {
    let session = sessions
        .get(&connection_id)
        .ok_or_else(|| TerminalError::new("session is not open"))?;
    let sink: Arc<dyn Sink> = Arc::new(ChannelSink(on_data));
    tauri::async_runtime::spawn_blocking(move || reattach_session(&session, sink))
        .await
        .map_err(|_| TerminalError::new("the replay was interrupted"))?
}

/// Bring `sink` up to date with what `session` showed before, then make it the
/// window. Replayed bytes are shown the way the window sees them now. Blocks
/// while the history is sent.
pub(crate) fn reattach_session(
    session: &Session,
    sink: Arc<dyn Sink>,
) -> Result<bool, TerminalError> {
    let screen = session
        .screen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or_else(|| TerminalError::new("the connection has no screen yet"))?;
    let backlog = screen
        .reattach(sink, &|raw| session.show(raw))
        .map_err(|e| TerminalError::new(e.to_string()))?;
    Ok(backlog.truncated)
}

/// Open a terminal and start streaming its bytes into `on_data`. Returns the
/// token of this open, which `terminal_close` needs to close it.
#[command]
pub async fn terminal_open(
    connection_id: String,
    on_data: Channel<InvokeResponseBody>,
    sessions: State<'_, Sessions>,
) -> Result<u64, TerminalError> {
    let (link, stop) = sessions.register(&connection_id)?;
    let token = sessions.token_of(&connection_id).unwrap_or(0);
    let session = sessions.get(&connection_id);
    let batcher = Batcher::new(link.subscribe());
    // Greet after subscribing, so the first line is not missed.
    link.push_rx(
        b"Serux demo terminal (v0.1)
",
    );
    stream_to_ui(batcher, session, stop, on_data);
    Ok(token)
}

/// Event: a key of the person was not sent because the AI or the system holds the
/// connection (AC-166). The window says so instead of dropping the key silently.
pub const INPUT_REJECTED_EVENT: &str = "input-rejected";

/// Event: who holds a connection changed. The window shows or hides the banner.
pub const LEASE_CHANGED_EVENT: &str = "write-lease-changed";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LeaseEvent {
    connection_id: String,
    lease: LeaseView,
}

/// Bytes the user typed in the terminal, to be written to the device. When the AI
/// holds the connection nothing is written and the window gets `input-rejected`.
#[command]
pub async fn terminal_input(
    connection_id: String,
    bytes: Vec<u8>,
    sessions: State<'_, Sessions>,
    app: tauri::AppHandle,
) -> Result<(), TerminalError> {
    if let InputOutcome::Rejected(_) = sessions.write_input(&connection_id, bytes)? {
        if let Some(lease) = sessions.lease_view(&connection_id) {
            let event = LeaseEvent {
                connection_id,
                lease,
            };
            let _ = app.emit(INPUT_REJECTED_EVENT, event);
        }
    }
    Ok(())
}

/// The window asks who holds a connection, for example after it reloads.
#[command]
pub async fn terminal_lease(
    connection_id: String,
    sessions: State<'_, Sessions>,
) -> Result<Option<LeaseView>, TerminalError> {
    Ok(sessions.lease_view(&connection_id))
}

/// The person takes the connection back (the banner's button or the hotkey).
/// `send_interrupt` also sends Ctrl-C to the running command.
#[command]
pub async fn terminal_takeover(
    connection_id: String,
    send_interrupt: bool,
    sessions: State<'_, Sessions>,
    app: tauri::AppHandle,
) -> Result<bool, TerminalError> {
    let took = sessions.takeover(&connection_id, send_interrupt)?;
    if let Some(lease) = sessions.lease_view(&connection_id) {
        let _ = app.emit(
            LEASE_CHANGED_EVENT,
            LeaseEvent {
                connection_id,
                lease,
            },
        );
    }
    Ok(took)
}

/// The on-screen terminal changed size. It is validated here; an SSH connection
/// also sends it to the server as a `window-change` request (F-SSH-03), so a
/// full-screen program redraws at the new size. A serial port has no such thing,
/// so for it the size is only checked.
#[command]
pub async fn terminal_resize(
    connection_id: String,
    rows: u16,
    cols: u16,
    sessions: State<'_, Sessions>,
    ssh: State<'_, crate::ssh_commands::SshConnections>,
    local: State<'_, crate::local_shell::LocalShells>,
) -> Result<(), TerminalError> {
    sessions.check_resize(&connection_id, rows, cols)?;
    // A local terminal sends the size to its own pseudo terminal.
    if local
        .resize(&connection_id, cols, rows)
        .map_err(|e| TerminalError::new(e.message))?
    {
        return Ok(());
    }
    // `ssh` only knows connections of its own kind; for any other id this is a no-op.
    ssh.resize(&connection_id, cols, rows)
        .map_err(TerminalError::new)
}

/// Switch between text (UTF-8 or GBK) and hex for what is shown. The stored
/// bytes do not change.
#[command]
pub async fn terminal_set_view(
    connection_id: String,
    view: ViewRequest,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    sessions.set_view(&connection_id, view)
}

#[command]
pub async fn terminal_close(
    connection_id: String,
    token: u64,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    // Only closes the session this token was issued for, so a close that
    // arrives after a re-open leaves the new session alone.
    sessions.remove_if_current(&connection_id, token);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::LinkState;

    #[test]
    fn register_creates_an_open_echoing_link() {
        let s = Sessions::default();
        let (link, stop) = s.register("com:demo").unwrap();

        assert_eq!(link.state(), LinkState::Open);
        assert!(!stop.load(Ordering::Relaxed));
        assert!(s.get("com:demo").is_some());
    }

    #[test]
    fn an_empty_id_is_refused_and_a_duplicate_id_replaces_the_old_one() {
        let s = Sessions::default();
        assert!(s.register("").is_err());
        s.register("a").unwrap();

        // Re-registering the same id is fine: the old session is stopped (see
        // `reopen_tests::registering_the_same_id_again_replaces_the_old_session`).
        assert!(s.register("a").is_ok());
        assert!(s.register("b").is_ok());
    }

    #[test]
    fn a_new_session_shows_utf8_text() {
        let s = Sessions::default();
        s.register("a").unwrap();

        assert_eq!(s.show("a", "hi".as_bytes()).unwrap(), b"hi");
    }

    #[test]
    fn switching_a_session_to_gbk_changes_only_what_is_shown() {
        let s = Sessions::default();
        let (link, _) = s.register("a").unwrap();
        let gbk = [0xD6, 0xD0];

        s.set_view("a", ViewRequest::text(CharsetRequest::Gbk))
            .unwrap();

        assert_eq!(s.show("a", &gbk).unwrap(), "\u{4e2d}".as_bytes());
        // The link and its record are untouched by a display change (RL-16).
        assert!(link.written().is_empty());
    }

    #[test]
    fn switching_a_session_to_hex_shows_a_dump() {
        let s = Sessions::default();
        s.register("a").unwrap();

        s.set_view("a", ViewRequest::hex()).unwrap();

        let shown = s.show("a", b"A").unwrap();
        assert!(String::from_utf8(shown)
            .unwrap()
            .starts_with("00000000  41"));
    }

    #[test]
    fn the_view_of_one_session_does_not_leak_into_another() {
        let s = Sessions::default();
        s.register("a").unwrap();
        s.register("b").unwrap();

        s.set_view("a", ViewRequest::hex()).unwrap();

        assert_eq!(s.show("b", b"A").unwrap(), b"A");
    }

    #[test]
    fn changing_the_view_of_an_unknown_session_is_an_error_not_a_panic() {
        let s = Sessions::default();

        assert!(s.set_view("nope", ViewRequest::hex()).is_err());
        assert!(s.show("nope", b"x").is_err());
    }

    #[test]
    fn the_view_request_reads_the_shape_the_ui_sends() {
        let text: ViewRequest = serde_json::from_str(r#"{"kind":"text","charset":"gbk"}"#).unwrap();
        let hex: ViewRequest = serde_json::from_str(r#"{"kind":"hex"}"#).unwrap();

        assert_eq!(text, ViewRequest::text(CharsetRequest::Gbk));
        assert_eq!(hex, ViewRequest::hex());
        assert!(serde_json::from_str::<ViewRequest>(r#"{"kind":"rtf"}"#).is_err());
    }

    #[test]
    fn input_reaches_the_link_as_plain_bytes_and_echoes_back() {
        let s = Sessions::default();
        let (link, _) = s.register("a").unwrap();
        let mut rx = link.subscribe();

        s.write_input("a", b"ls\r".to_vec()).unwrap();

        assert_eq!(link.written(), b"ls\r");
        assert_eq!(&*rx.try_recv().unwrap().bytes, b"ls\r");
    }

    #[test]
    fn input_to_an_unknown_session_is_an_error_not_a_panic() {
        let s = Sessions::default();

        assert!(s.write_input("nope", b"x".to_vec()).is_err());
    }

    #[test]
    fn resize_checks_the_session_and_refuses_a_zero_size() {
        let s = Sessions::default();
        s.register("a").unwrap();

        assert!(s.check_resize("a", 24, 80).is_ok());
        assert!(s.check_resize("a", 0, 80).is_err());
        assert!(s.check_resize("a", 24, 0).is_err());
        assert!(s.check_resize("nope", 24, 80).is_err());
    }

    #[test]
    fn remove_stops_the_stream_closes_the_link_and_frees_the_id() {
        let s = Sessions::default();
        let (link, stop) = s.register("a").unwrap();
        s.remove("a");

        assert!(stop.load(Ordering::Relaxed));
        assert_eq!(link.state(), LinkState::Closed);
        assert!(s.get("a").is_none());
        assert!(s.register("a").is_ok(), "the id can be used again");
    }

    #[test]
    fn removing_an_unknown_session_is_harmless() {
        Sessions::default().remove("never-opened");
    }

    #[test]
    fn input_after_close_is_an_error() {
        let s = Sessions::default();
        s.register("a").unwrap();
        s.remove("a");

        assert!(s.write_input("a", b"x".to_vec()).is_err());
    }
}

#[cfg(test)]
mod reopen_tests {
    use super::*;
    use serux_transport::LinkState;

    /// Prove-It for the "session is already open" bug: the window ran the open
    /// effect twice (React StrictMode) and the second call failed, leaving the
    /// panel with the error and no stream. Re-opening the same id must succeed.
    #[test]
    fn registering_the_same_id_again_replaces_the_old_session() {
        let s = Sessions::default();
        let (old_link, old_stop) = s.register("com:demo").unwrap();

        let (new_link, _new_stop) = s.register("com:demo").unwrap();

        // The second open is given its own link.
        assert!(!Arc::ptr_eq(&old_link, &new_link));
        // The first session is stopped and closed, so its spawned task ends.
        assert!(old_stop.load(Ordering::Relaxed));
        assert_eq!(old_link.state(), LinkState::Closed);
        // The new session is live.
        assert_eq!(new_link.state(), LinkState::Open);
        // Only one session is tracked under the id.
        assert!(s.get("com:demo").is_some());
    }
}

#[cfg(test)]
mod late_close_tests {
    use super::*;
    use serux_transport::LinkState;

    /// StrictMode runs open, close, open. The first close can reach the backend
    /// after the second open. It must close only the session it belongs to, or
    /// the live terminal disappears right after the window shows.
    #[test]
    fn a_late_close_of_the_old_session_does_not_close_the_new_one() {
        let s = Sessions::default();
        let (old_link, _) = s.register("com:demo").unwrap();
        let old_token = s.token_of("com:demo").unwrap();

        let (new_link, new_stop) = s.register("com:demo").unwrap();
        s.remove_if_current("com:demo", old_token);

        assert_eq!(
            new_link.state(),
            LinkState::Open,
            "the new session must survive"
        );
        assert!(!new_stop.load(Ordering::Relaxed));
        assert!(s.get("com:demo").is_some());
        assert_eq!(old_link.state(), LinkState::Closed);
    }

    #[test]
    fn closing_with_the_current_token_does_close_it() {
        let s = Sessions::default();
        let (link, stop) = s.register("a").unwrap();
        let token = s.token_of("a").unwrap();

        s.remove_if_current("a", token);

        assert!(stop.load(Ordering::Relaxed));
        assert_eq!(link.state(), LinkState::Closed);
        assert!(s.get("a").is_none());
    }

    #[test]
    fn every_registration_gets_a_different_token() {
        let s = Sessions::default();
        s.register("a").unwrap();
        let first = s.token_of("a").unwrap();
        s.register("a").unwrap();

        assert_ne!(first, s.token_of("a").unwrap());
    }
}

#[cfg(test)]
mod any_link_tests {
    use super::*;
    use serux_transport::{LinkState, RxChunk};
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::broadcast;

    /// A link that is not a `MemLink`: records its writes and how often it was closed.
    struct FakeLink {
        tx: broadcast::Sender<RxChunk>,
        written: Mutex<Vec<u8>>,
        closed: AtomicUsize,
    }

    impl ByteLink for FakeLink {
        fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
            self.written
                .lock()
                .unwrap()
                .extend_from_slice(bytes.as_slice());
            Ok(())
        }
        fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
            self.tx.subscribe()
        }
        fn state(&self) -> LinkState {
            LinkState::Open
        }
    }

    fn fake() -> Arc<FakeLink> {
        let (tx, _) = broadcast::channel(8);
        Arc::new(FakeLink {
            tx,
            written: Mutex::new(Vec::new()),
            closed: AtomicUsize::new(0),
        })
    }

    fn closer(link: &Arc<FakeLink>) -> Closer {
        let link = Arc::clone(link);
        Box::new(move || {
            link.closed.fetch_add(1, Ordering::SeqCst);
        })
    }

    #[test]
    fn dirty_a_person_typing_without_enter_makes_the_session_dirty_until_enter() {
        let s = Sessions::default();
        let link = fake();
        s.attach("com:thor", link.clone(), closer(&link)).unwrap();
        let session = s.get("com:thor").unwrap();

        session.note_output(b"root@thor:~# ");
        assert_eq!(session.console_state(), ConsoleState::ShellIdle);
        s.write_input("com:thor", b"ls".to_vec()).unwrap();
        assert_eq!(session.console_state(), ConsoleState::ShellDirty);
        s.write_input("com:thor", b"\r".to_vec()).unwrap();
        assert_eq!(session.console_state(), ConsoleState::ShellIdle);
    }

    #[test]
    fn a_session_exposes_the_classify_rules_of_its_profile() {
        let s = Sessions::default();
        let link = fake();
        s.attach("com:thor", link.clone(), closer(&link)).unwrap();
        // The built-in linux-posix profile has no entries yet.
        assert!(s.get("com:thor").unwrap().classify_rules().is_empty());
    }

    #[test]
    fn a_session_can_hold_any_byte_link_and_input_reaches_it() {
        let s = Sessions::default();
        let link = fake();

        s.attach("com:thor", link.clone(), closer(&link)).unwrap();
        s.write_input("com:thor", b"ls\r".to_vec()).unwrap();

        assert_eq!(*link.written.lock().unwrap(), b"ls\r");
    }

    #[test]
    fn a_bound_model_follows_the_resize_and_the_view_of_the_window() {
        use crate::term_model::{TermModel, TermModels};
        let s = Sessions::default();
        let link = fake();
        s.attach("com:thor", link.clone(), closer(&link)).unwrap();
        let models = TermModels::default();
        let model = TermModel::new("thor-a", "com:thor");
        models.insert(Arc::clone(&model));
        s.bind_model("com:thor", model.clone());

        s.check_resize("com:thor", 40, 120).unwrap();
        assert!(s.check_resize("com:thor", 0, 120).is_err());
        s.set_view("com:thor", ViewRequest::text(CharsetRequest::Gbk))
            .unwrap();
        model.feed(time::OffsetDateTime::now_utc(), &[0xD6, 0xD0, b'\r', b'\n']);

        let screen = models.screen("thor-a", "com:thor").unwrap().snapshot;
        assert_eq!((screen.rows, screen.cols), (40, 120));
        let read = models.recent_lines("thor-a", "com:thor", 1).unwrap();
        assert_eq!(read.lines[0].text, "中");
    }

    #[test]
    fn closing_a_session_runs_the_closer_of_its_link_once() {
        let s = Sessions::default();
        let link = fake();
        s.attach("com:thor", link.clone(), closer(&link)).unwrap();
        let token = s.token_of("com:thor").unwrap();

        s.remove_if_current("com:thor", token);
        s.remove_if_current("com:thor", token);

        assert_eq!(link.closed.load(Ordering::SeqCst), 1);
        assert!(s.get("com:thor").is_none());
    }

    #[test]
    fn attaching_over_an_existing_id_closes_the_old_link() {
        let s = Sessions::default();
        let old = fake();
        s.attach("com:thor", old.clone(), closer(&old)).unwrap();
        let new = fake();

        s.attach("com:thor", new.clone(), closer(&new)).unwrap();

        assert_eq!(old.closed.load(Ordering::SeqCst), 1);
        assert_eq!(new.closed.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn an_empty_id_is_refused_when_attaching() {
        let s = Sessions::default();
        let link = fake();

        assert!(s.attach("", link.clone(), closer(&link)).is_err());
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[test]
    fn a_frame_is_eight_header_bytes_then_the_payload_unchanged() {
        let ts = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();

        let frame = encode_frame(ts, b"hello\r\n");

        assert_eq!(frame.len(), FRAME_HEADER_LEN + 7);
        assert_eq!(&frame[FRAME_HEADER_LEN..], b"hello\r\n");
    }

    #[test]
    fn the_header_is_milliseconds_since_the_epoch_big_endian() {
        let ts = OffsetDateTime::from_unix_timestamp_nanos(1_700_000_000_123_000_000).unwrap();

        let frame = encode_frame(ts, b"x");

        let ms = u64::from_be_bytes(frame[..8].try_into().unwrap());
        assert_eq!(ms, 1_700_000_000_123);
    }

    #[test]
    fn a_time_before_the_epoch_is_sent_as_zero() {
        let ts = OffsetDateTime::from_unix_timestamp(-5).unwrap();

        let frame = encode_frame(ts, b"x");

        assert_eq!(u64::from_be_bytes(frame[..8].try_into().unwrap()), 0);
    }

    #[test]
    fn binary_payloads_pass_through_untouched() {
        let ts = OffsetDateTime::from_unix_timestamp(1).unwrap();
        let payload: Vec<u8> = (0..=255).collect();

        assert_eq!(
            &encode_frame(ts, &payload)[FRAME_HEADER_LEN..],
            &payload[..]
        );
    }
}

#[cfg(test)]
#[path = "terminal_lease_tests.rs"]
mod lease_tests;

#[cfg(test)]
#[path = "ssh_terminal_tests.rs"]
mod ssh_terminal_tests;

#[cfg(test)]
#[path = "terminal_fold_tests.rs"]
mod fold_tests;
