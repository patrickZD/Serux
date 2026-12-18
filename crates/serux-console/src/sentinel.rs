//! Running a command on a serial Linux shell (DESIGN.md 4.7.2, AC-164, T132).
//!
//! The command is wrapped into one line: print a begin marker, run the command,
//! print an end marker with `$?`. What lies between the markers is the output, and
//! the number in the end marker is the exit code. The markers carry a per-action
//! nonce, and the echo of the line shows `%s` where the nonce goes, so the echo
//! never looks like a marker, however the console wraps it.
//!
//! The result is what was observed (RL-09): no end marker means no exit code.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use regex::bytes::Regex as BytesRegex;
use regex::Regex;
use serux_policy::{AiAction, Approved};
use serux_term::ansi::Stripper;
use serux_transport::{ByteLink, LinkState};
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use tokio::sync::broadcast::error::RecvError;

use crate::execute::{authorize, ActionLog, Channel, ExecError, Finish, SendPlan};
use crate::lease::TakeoverFlag;
use crate::line_check::{self, Reject, MAX_SERIAL_CMD_BYTES};
use crate::profile::Profile;
use crate::state::{ConsoleState, NotIdle};
use crate::sudo_serial::{SerialSudo, SudoDrive};

/// Added to the end of a line that looks like a kernel message in the output, so
/// the model knows it may not belong to the command.
pub const ASYNC_KERNEL_NOTE: &str = "（可能是内核异步输出）";

/// Most output kept for one command. A serial line cannot fill this inside the
/// longest timeout at 115200 baud; a faster one is cut off and reported.
const MAX_WINDOW_BYTES: usize = 4 * 1024 * 1024;

/// How often the link is looked at while waiting for output.
const POLL: Duration = Duration::from_millis(50);

const MAX_NONCE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrapError;

fn nonce_ok(nonce: &str) -> bool {
    !nonce.is_empty()
        && nonce.len() <= MAX_NONCE
        && nonce.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The line to type for `command`, from the profile's template, without the line
/// ending. The nonce is letters and digits only, so it is safe in a shell word.
pub fn wrap(profile: &Profile, command: &str, nonce: &str) -> Result<String, WrapError> {
    if !nonce_ok(nonce) {
        return Err(WrapError);
    }
    Ok(profile
        .completion
        .template
        .replace("{cmd}", command)
        .replace("{nonce}", nonce))
}

/// What reading the output has found so far.
#[derive(Debug)]
pub enum Progress {
    Waiting,
    Finished {
        /// The raw bytes between the markers, one trailing line break removed.
        output: Vec<u8>,
        /// `None` when the end marker has no number that fits.
        exit_code: Option<i32>,
    },
    /// More output than `MAX_WINDOW_BYTES`.
    Overflow,
}

/// Finds the output of one command in what the console prints.
pub struct Window {
    begin: BytesRegex,
    end: BytesRegex,
    stripper: Stripper,
    raw: Vec<u8>,
    /// Where the output starts: just after the begin marker.
    from: Option<usize>,
    /// Where the interrupt was sent, to look for the prompt after it.
    interrupted_at: Option<usize>,
}

impl Window {
    pub fn new(profile: &Profile, nonce: &str) -> Result<Self, WrapError> {
        if !nonce_ok(nonce) {
            return Err(WrapError);
        }
        let compile = |pattern: &str| {
            BytesRegex::new(&pattern.replace("{nonce}", nonce)).map_err(|_| WrapError)
        };
        Ok(Self {
            begin: compile(&profile.completion.begin_pattern)?,
            end: compile(&profile.completion.end_pattern)?,
            stripper: Stripper::new(),
            raw: Vec::new(),
            from: None,
            interrupted_at: None,
        })
    }

    pub fn push(&mut self, bytes: &[u8]) -> Progress {
        self.raw.extend(self.stripper.strip(bytes));
        if self.raw.len() > MAX_WINDOW_BYTES {
            return Progress::Overflow;
        }
        if self.from.is_none() {
            self.from = self.begin.find(&self.raw).map(|m| m.end());
        }
        let Some(from) = self.from else {
            return Progress::Waiting;
        };
        let Some(caps) = self.end.captures(&self.raw[from..]) else {
            return Progress::Waiting;
        };
        let (whole, number) = (caps.get(0), caps.get(1));
        let stop = from + whole.map_or(0, |m| m.start());
        let exit_code = number
            .and_then(|m| std::str::from_utf8(m.as_bytes()).ok())
            .and_then(|n| n.parse::<i32>().ok());
        Progress::Finished {
            output: trim_one_break(&self.raw[from..stop]).to_vec(),
            exit_code,
        }
    }

    /// Note that an interrupt was just sent.
    pub fn mark_interrupt(&mut self) {
        self.interrupted_at = Some(self.raw.len());
    }

    /// What the command printed before it ended, when the begin marker was seen but the
    /// end marker never was: a pager waiting at its prompt, a `tail` still running, a
    /// cable pulled mid-line. `None` when the begin marker itself never came, because then
    /// nothing here belongs to the command. The end marker, should it have arrived, is
    /// cut off: this is called only when it did not.
    pub fn seen(&self) -> Option<Vec<u8>> {
        let from = self.from?;
        let out = &self.raw[from..];
        let stop = self.end.find(out).map_or(out.len(), |m| m.start());
        Some(trim_one_break(&out[..stop]).to_vec())
    }

    /// The text after the interrupt ends in a shell prompt.
    pub fn back_at_prompt(&self, profile: &Profile) -> bool {
        let Some(at) = self.interrupted_at else {
            return false;
        };
        let after = String::from_utf8_lossy(&self.raw[at..]);
        let last = after.rsplit('\n').next().unwrap_or_default();
        profile.is_prompt(last)
    }
}

/// The output starts after the begin marker's line break and ends before the line
/// break that the end marker's `printf` printed first.
fn trim_one_break(bytes: &[u8]) -> &[u8] {
    let bytes = bytes
        .strip_prefix(b"\r\n")
        .or_else(|| bytes.strip_prefix(b"\n"))
        .unwrap_or(bytes);
    bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes)
}

/// The output as text for the model: line breaks as `\n`, and lines that look like
/// kernel messages marked. Returns the text and how many lines were marked.
fn present(output: &[u8]) -> (String, usize) {
    // The sudo prompt marker is Serux's own, not device output: the model and the
    // action card never see it (DESIGN.md 4.8.5).
    let clean = crate::sudo::strip_markers(output);
    let text = String::from_utf8_lossy(&clean).replace("\r\n", "\n");
    let Ok(kernel) = Regex::new(r"^\[\s*\d+\.\d+\]") else {
        return (text, 0);
    };
    let mut marked = 0;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if kernel.is_match(line) {
                marked += 1;
                format!("{line}{ASYNC_KERNEL_NOTE}")
            } else {
                line.to_owned()
            }
        })
        .collect();
    (lines.join("\n"), marked)
}

/// Why a serial command was not sent.
#[derive(Debug, PartialEq, Eq)]
pub enum SerialError {
    /// The console is not at an idle prompt. Nothing was recorded or sent.
    NotIdle(NotIdle),
    /// The command cannot be sent as one line. Nothing was recorded or sent.
    Rejected(Reject),
    BadNonce,
    /// An audit record could not be written, so no byte was sent (RL-10).
    Audit,
    /// The person took over before any byte was sent. Nothing was recorded.
    Cancelled,
}

/// What a serial run needs besides the command.
#[derive(Debug)]
pub struct SerialRun<'a> {
    pub profile: &'a Profile,
    /// A fresh random value for this action; letters and digits only.
    pub nonce: &'a str,
    /// How long the command may run before it is interrupted.
    pub timeout: Duration,
    /// How long to wait for the prompt after the interrupt (`<INTERRUPT_GRACE_MS>`).
    pub grace: Duration,
    /// Set when the person takes over (`WriteLease::takeover`). Polled every
    /// `POLL`, so a takeover ends the run within 50 ms (RL-05, AC-08).
    pub takeover: Option<TakeoverFlag>,
    /// What carries the bytes: `Serial`, or `Terminal` for the PTY shell of an SSH
    /// connection the person is also using (T135). The steps are the same.
    pub channel: Channel,
    /// Set when a command that starts with `sudo` may be answered at its password prompt
    /// (ADR-0058). `None`: such a command is sent as it is and waits for the timeout.
    pub sudo: Option<SerialSudo<'a>>,
}

impl SerialRun<'_> {
    fn taken_over(&self) -> bool {
        self.takeover
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }

    /// What `wait_for_end` needs. The password source is left out: it is not `Sync`, and a
    /// wait that borrowed the whole run could not be held across an `.await` on a thread.
    fn wait(&self) -> Wait<'_> {
        Wait {
            profile: self.profile,
            timeout: self.timeout,
            grace: self.grace,
            takeover: self.takeover.clone(),
        }
    }
}

struct Wait<'a> {
    profile: &'a Profile,
    timeout: Duration,
    grace: Duration,
    takeover: Option<TakeoverFlag>,
}

impl Wait<'_> {
    fn taken_over(&self) -> bool {
        self.takeover
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::SeqCst))
    }
}

/// What came of a command that was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialReport {
    pub action_id: String,
    /// The channel the command ran on, so the result can say so.
    pub channel: Channel,
    pub status: ActionStatus,
    /// Set only when the end marker was seen with a number in it.
    pub exit_code: Option<i32>,
    /// `timeout`, `no_prompt_after_interrupt`, `link_closed`, `write_failed`,
    /// `output_limit`, `taken_over`, `reboot_detected`. The caller may further
    /// override when the external console state indicates a reboot after timeout.
    pub reason: Option<String>,
    /// The output between the markers, as text, kernel lines marked.
    pub output: String,
    pub async_kernel_lines: usize,
    pub duration: Duration,
    pub finish_audited: bool,
    /// The console may be in a state nobody can describe: the write lease goes
    /// back to the person and they are told.
    pub release_write_lease: bool,
}

/// How the wait for the end of a command ended.
enum Ended {
    Marker {
        output: Vec<u8>,
        exit_code: Option<i32>,
    },
    TimedOut,
    NoPrompt,
    LinkClosed,
    /// The port refused a write while the link stayed open.
    WriteFailed,
    Overflow,
    TakenOver,
    /// The console state machine saw boot output while waiting for the end marker,
    /// which means the device rebooted. No exit code is known (RL-09).
    Reboot,
    /// The sudo step ended the run: `auth_failed`, `user_cancelled`, `echo_on`,
    /// `audit_failed` or `write_failed`.
    Sudo(&'static str),
}

/// Wraps `approved`'s command into one line, records `action.approved` and
/// `action.started`, types it, and waits for the end marker.
///
/// `sent_text` is the command as it may be recorded: redacted by the caller. The
/// audit holds it wrapped (what went on the wire) and the original command.
/// `state` must be `shell_idle`. A command that fails the one-line check, and a
/// console that is not idle, are refused before anything is recorded or sent.
pub async fn run_serial(
    approved: Approved<AiAction>,
    sent_text: &str,
    state: ConsoleState,
    link: &dyn ByteLink,
    log: &dyn ActionLog,
    mut run: SerialRun<'_>,
) -> Result<SerialReport, SerialError> {
    state.check_run_command().map_err(SerialError::NotIdle)?;
    if run.taken_over() {
        return Err(SerialError::Cancelled);
    }
    let original = approved.action().command.clone();
    line_check::check(&original, MAX_SERIAL_CMD_BYTES).map_err(SerialError::Rejected)?;
    let mut window = Window::new(run.profile, run.nonce).map_err(|_| SerialError::BadNonce)?;
    let mut command = original.clone();
    let mut shown_command = sent_text.to_owned();
    let mut drive = None;
    if let Some(sudo) = run.sudo.take() {
        let connection = &approved.action().connection;
        let plan = SudoDrive::plan(sudo, &original, sent_text, connection)
            .map_err(|_| SerialError::BadNonce)?;
        if let Some(rewrite) = plan {
            command = rewrite.wire;
            shown_command = rewrite.shown;
            drive = Some(rewrite.drive);
        }
    }
    let wire = wrap(run.profile, &command, run.nonce).map_err(|_| SerialError::BadNonce)?;
    let shown = wrap(run.profile, &shown_command, run.nonce).map_err(|_| SerialError::BadNonce)?;
    let plan = SendPlan {
        channel: run.channel,
        wire: format!("{wire}{}", run.profile.line_ending).into_bytes(),
        sent_text: shown,
        write_owner: "ai".to_owned(),
    };
    let mut rx = link.subscribe();
    let started = authorize(approved, &plan, Some(&original), log).map_err(|e| match e {
        ExecError::Audit => SerialError::Audit,
        _ => SerialError::BadNonce,
    })?;
    if let Some(d) = drive.as_mut() {
        d.bind(started.action_id());
    }
    let begun = Instant::now();
    let ended = match type_line(link, &plan.wire, run.profile).await {
        Ok(()) => wait_for_end(&mut rx, link, &mut window, &run.wait(), begun, (log, drive)).await,
        Err(()) => {
            // Part of the line may be on the console already: clear it so the next command
            // does not run glued to it. Best effort; the person is told either way. The
            // echo of the half line carries no expanded marker, so what was seen is empty and
            // the result is right to say so: the command did not run (2026-12-04).
            let closed = link.state() == LinkState::Closed;
            if !closed {
                let _ = link.write(WriteBytes::Plain(
                    run.profile.interrupt.clone().into_bytes(),
                ));
            }
            if closed {
                Ended::LinkClosed
            } else {
                Ended::WriteFailed
            }
        }
    };
    let duration = begun.elapsed();
    let report = report_of(started.action_id(), run.channel, ended, duration, &window);
    let finish = Finish {
        status: report.status,
        exit_code: report.exit_code,
        duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        output_bytes: report.output.len() as u64,
        truncated_bytes: 0,
        async_kernel_lines: u32::try_from(report.async_kernel_lines).unwrap_or(u32::MAX),
        reason: report.reason.clone(),
    };
    let finish_audited = started.finish(log, finish).is_ok();
    Ok(SerialReport {
        finish_audited,
        ..report
    })
}

/// Send the line, one character at a time when the profile asks for a delay.
async fn type_line(link: &dyn ByteLink, wire: &[u8], profile: &Profile) -> Result<(), ()> {
    if profile.char_delay_ms == 0 {
        return link.write(WriteBytes::Plain(wire.to_vec())).map_err(|_| ());
    }
    for byte in wire {
        link.write(WriteBytes::Plain(vec![*byte])).map_err(|_| ())?;
        tokio::time::sleep(Duration::from_millis(profile.char_delay_ms)).await;
    }
    Ok(())
}

async fn wait_for_end(
    rx: &mut tokio::sync::broadcast::Receiver<serux_transport::RxChunk>,
    link: &dyn ByteLink,
    window: &mut Window,
    run: &Wait<'_>,
    begun: Instant,
    (log, mut sudo): (&dyn ActionLog, Option<SudoDrive<'_>>),
) -> Ended {
    let mut deadline = begun + run.timeout;
    let mut grace_ends: Option<Instant> = None;
    // A local state machine detects boot output while waiting for the sentinel
    // end marker. If the console enters BootLog the device has rebooted and the
    // marker will never arrive, so there is no point waiting for the timeout.
    let mut reboot = RebootSignal::default();
    loop {
        if run.taken_over() {
            return Ended::TakenOver;
        }
        let wake = (Instant::now() + POLL).min(grace_ends.unwrap_or(deadline));
        match tokio::time::timeout_at(wake.into(), rx.recv()).await {
            Ok(Ok(chunk)) => {
                if let Some(drive) = sudo.as_mut() {
                    let asked = Instant::now();
                    if let Some(why) = drive.on_chunk(&chunk.bytes, link, log).await {
                        let _ = link.write(WriteBytes::Plain(
                            run.profile.interrupt.clone().into_bytes(),
                        ));
                        return Ended::Sudo(why);
                    }
                    deadline += asked.elapsed();
                }
                // Feed the state machine before checking the sentinel window:
                // boot output never contains the end marker.
                if reboot.feed(&chunk.bytes) {
                    return Ended::Reboot;
                }
                match window.push(&chunk.bytes) {
                    Progress::Finished { output, exit_code } => {
                        return Ended::Marker { output, exit_code };
                    }
                    Progress::Overflow => {
                        let _ = link.write(WriteBytes::Plain(
                            run.profile.interrupt.clone().into_bytes(),
                        ));
                        return Ended::Overflow;
                    }
                    Progress::Waiting
                        if grace_ends.is_some() && window.back_at_prompt(run.profile) =>
                    {
                        return Ended::TimedOut;
                    }
                    Progress::Waiting => {}
                }
            }
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) => return Ended::LinkClosed,
            Err(_) => {
                if link.state() == LinkState::Closed {
                    return Ended::LinkClosed;
                }
                let now = Instant::now();
                match grace_ends {
                    None if now >= deadline => {
                        window.mark_interrupt();
                        let sent = link.write(WriteBytes::Plain(
                            run.profile.interrupt.clone().into_bytes(),
                        ));
                        if sent.is_err() {
                            return Ended::LinkClosed;
                        }
                        grace_ends = Some(now + run.grace);
                    }
                    Some(end) if now >= end => return Ended::NoPrompt,
                    _ => {}
                }
            }
        }
    }
}

fn report_of(
    action_id: &str,
    channel: Channel,
    ended: Ended,
    duration: Duration,
    window: &Window,
) -> SerialReport {
    let base = SerialReport {
        action_id: action_id.to_owned(),
        channel,
        status: ActionStatus::Unknown,
        exit_code: None,
        reason: None,
        output: String::new(),
        async_kernel_lines: 0,
        duration,
        finish_audited: false,
        release_write_lease: false,
    };
    match ended {
        Ended::Marker { output, exit_code } => {
            let (output, async_kernel_lines) = present(&output);
            let status = match exit_code {
                Some(0) => ActionStatus::Succeeded,
                Some(_) => ActionStatus::Failed,
                // The end marker came without a number: finished, code unreadable.
                None => ActionStatus::Completed,
            };
            SerialReport {
                status,
                exit_code,
                output,
                async_kernel_lines,
                ..base
            }
        }
        // No end marker: the status stays `unknown` or `timed_out` and there is no exit code
        // (RL-09), but what the command printed before it was cut off is returned as it was
        // seen (2026-12-04). The model decides on it; it never counts as a finished result.
        Ended::TimedOut => unfinished(base, ActionStatus::TimedOut, "timeout", false, window),
        Ended::NoPrompt => unfinished(
            base,
            ActionStatus::Unknown,
            "no_prompt_after_interrupt",
            true,
            window,
        ),
        Ended::LinkClosed => unfinished(base, ActionStatus::Unknown, "link_closed", true, window),
        // The state machine saw boot output: the device rebooted and the end marker
        // will never arrive. Release the lease so the person (or login) can proceed.
        Ended::Reboot => unfinished(base, ActionStatus::Unknown, "reboot_detected", true, window),
        Ended::WriteFailed => unfinished(base, ActionStatus::Unknown, "write_failed", true, window),
        Ended::Overflow => unfinished(base, ActionStatus::Unknown, "output_limit", true, window),
        // The person has the lease already; what the command did is not known.
        Ended::TakenOver => unfinished(base, ActionStatus::Unknown, "taken_over", false, window),
        // sudo was asked for and did not come to a command: nothing ran, or what ran is not
        // known. The console may sit anywhere, so the person gets the lease back (ADR-0058 D7).
        Ended::Sudo(why) => unfinished(base, ActionStatus::Failed, why, true, window),
    }
}

/// A run that ended without its end marker: what was seen of the output, and why it ended.
fn unfinished(
    base: SerialReport,
    status: ActionStatus,
    reason: &str,
    release: bool,
    window: &Window,
) -> SerialReport {
    let (output, async_kernel_lines) = window.seen().map_or((String::new(), 0), |b| present(&b));
    SerialReport {
        status,
        reason: Some(reason.to_owned()),
        release_write_lease: release,
        output,
        async_kernel_lines,
        ..base
    }
}

/// Longest line kept while looking for a boot-start line.
const SIGNAL_LINE_MAX: usize = 256;

/// Tells a real restart from asynchronous kernel output while a command runs.
/// A late `[ 2090.76]` driver line, or `dmesg` output, is not a restart; an
/// un-timestamped boot banner is.
#[derive(Default)]
struct RebootSignal {
    line: Vec<u8>,
}

impl RebootSignal {
    fn feed(&mut self, bytes: &[u8]) -> bool {
        for &b in bytes {
            if b == b'\n' {
                let hit = Self::is_boot_start(&self.line);
                self.line.clear();
                if hit {
                    return true;
                }
            } else if self.line.len() < SIGNAL_LINE_MAX {
                self.line.push(b);
            }
        }
        false
    }

    /// Bootloader and early-kernel banners carry no kernel timestamp, so `dmesg`
    /// output (every line stamped) and async driver lines never match.
    fn is_boot_start(line: &[u8]) -> bool {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        text.starts_with("Starting kernel")
            || text.starts_with("U-Boot ")
            || text.starts_with("Booting Linux")
    }
}
