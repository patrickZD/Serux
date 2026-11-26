//! One command on its own SSH exec channel (DESIGN.md 4.4, T127, AC-163).
//!
//! The channel is opened on the connection that already carries the FAE's shell,
//! asks for no PTY, and is separate from the shell channel, so a failure here
//! cannot reach the terminal (RL-06). stdout and stderr are kept apart. An exit
//! code exists only if the server sent `exit-status`; a channel that closes
//! without one is `Unknown`, never 0 (RL-09).

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use russh::ChannelMsg;
use serux_types::frame::Stream;
use serux_types::secret::WriteBytes;
use tokio::time::Instant;

use super::error::SshError;
use super::link::SshLink;

/// The `ext` code of stderr in an extended-data packet (RFC 4254 section 5.2).
const STDERR: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExecLimits {
    /// How long the whole command may take before the channel is closed.
    pub timeout: Duration,
    /// Bytes kept per stream. Beyond it only the head and the tail are kept.
    pub max_output: usize,
}

/// What a stream produced: the first and the last bytes, and how many bytes in
/// between were dropped. `head + omitted + tail` is everything the command wrote.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Captured {
    pub head: Vec<u8>,
    pub tail: Vec<u8>,
    pub omitted: u64,
}

impl Captured {
    /// Every byte the stream carried, kept or not.
    pub fn total(&self) -> u64 {
        (self.head.len() + self.tail.len()) as u64 + self.omitted
    }
}

/// How the command ended, as observed (RL-09).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecOutcome {
    Exited(i32),
    /// Killed by a signal; the name is the server's, such as `KILL`.
    Signaled(String),
    /// The channel ended without an `exit-status`, or the connection was lost.
    Unknown,
    /// The time ran out and the channel was closed. The remote process may still be running.
    TimedOut,
    /// The caller ended it (`ExecControl::Stop`, or no secret to give) and the
    /// channel was closed. The remote process may still be running.
    Stopped,
}

/// What the caller wants after seeing a chunk of output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecControl {
    Continue,
    /// Write a secret to the command's stdin; the transport asks for it with the
    /// `secret` function and waits for the answer.
    NeedSecret,
    /// Close the channel now.
    Stop,
}

/// The answer to a request for a secret. `None` means there is none to give, and
/// the command is stopped.
pub type SecretFuture = Pin<Box<dyn Future<Output = Option<WriteBytes>> + Send>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecResult {
    pub stdout: Captured,
    pub stderr: Captured,
    pub outcome: ExecOutcome,
}

/// Keeps the first `head_cap` bytes and the last `tail_cap` bytes of a stream.
struct HeadTail {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    head_cap: usize,
    tail_cap: usize,
    omitted: u64,
}

impl HeadTail {
    fn new(max: usize) -> Self {
        let head_cap = max / 2;
        Self {
            head: Vec::new(),
            tail: VecDeque::new(),
            head_cap,
            tail_cap: max - head_cap,
            omitted: 0,
        }
    }

    fn push(&mut self, data: &[u8]) {
        let room = self.head_cap.saturating_sub(self.head.len());
        let (to_head, rest) = data.split_at(room.min(data.len()));
        self.head.extend_from_slice(to_head);
        // Only the last `tail_cap` bytes of `rest` can survive, so skip the others unread.
        let skip = rest.len().saturating_sub(self.tail_cap);
        self.omitted += skip as u64;
        self.tail.extend(&rest[skip..]);
        let over = self.tail.len().saturating_sub(self.tail_cap);
        self.tail.drain(..over);
        self.omitted += over as u64;
    }

    fn finish(self) -> Captured {
        Captured {
            head: self.head,
            tail: self.tail.into_iter().collect(),
            omitted: self.omitted,
        }
    }
}

impl SshLink {
    /// Run `command` on a new exec channel and wait for it to end.
    ///
    /// `Err` means the channel could not be opened or started, so nothing ran.
    /// Once the command has been sent, every ending is an `Ok` with what was seen.
    pub async fn exec(&self, command: &str, limits: ExecLimits) -> Result<ExecResult, SshError> {
        self.exec_with(command, limits, &mut |_, _| {}).await
    }

    /// As `exec`, and `on_output` gets every chunk as it arrives, whole and in
    /// order, so the caller can keep all of the output while the result keeps only
    /// the head and the tail.
    pub async fn exec_with(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) + Send),
    ) -> Result<ExecResult, SshError> {
        let mut watch = |stream: Stream, bytes: &[u8]| {
            on_output(stream, bytes);
            ExecControl::Continue
        };
        let mut no_secret = || -> SecretFuture { Box::pin(async { None }) };
        self.exec_driven(command, limits, &mut watch, &mut no_secret)
            .await
    }

    /// As `exec_with`, and the caller steers the run: after each chunk
    /// `on_output` says whether to go on, to write a secret to stdin, or to stop.
    /// Time spent waiting for `secret` does not count against the timeout.
    pub async fn exec_driven(
        &self,
        command: &str,
        limits: ExecLimits,
        on_output: &mut (dyn FnMut(Stream, &[u8]) -> ExecControl + Send),
        secret: &mut (dyn FnMut() -> SecretFuture + Send),
    ) -> Result<ExecResult, SshError> {
        if !self.is_open() {
            return Err(SshError::Disconnected);
        }
        let mut deadline = Instant::now() + limits.timeout;
        let mut channel = self
            .session_handle()
            .channel_open_session()
            .await
            .map_err(|e| SshError::Other(e.to_string()))?;
        channel
            .exec(true, command.as_bytes().to_vec())
            .await
            .map_err(|e| SshError::Other(e.to_string()))?;

        let mut out = HeadTail::new(limits.max_output);
        let mut err = HeadTail::new(limits.max_output);
        let mut exit = None;
        let outcome = loop {
            let control = match tokio::time::timeout_at(deadline, channel.wait()).await {
                Err(_) => {
                    let _ = channel.close().await;
                    break ExecOutcome::TimedOut;
                }
                Ok(None | Some(ChannelMsg::Close)) => break exit.unwrap_or(ExecOutcome::Unknown),
                Ok(Some(ChannelMsg::Data { data })) => {
                    out.push(&data);
                    on_output(Stream::Stdout, &data)
                }
                Ok(Some(ChannelMsg::ExtendedData { data, ext })) if ext == STDERR => {
                    err.push(&data);
                    on_output(Stream::Stderr, &data)
                }
                Ok(Some(ChannelMsg::ExitStatus { exit_status })) => {
                    // A code above `i32::MAX` is not a real exit code; keep it unknown.
                    exit = i32::try_from(exit_status).ok().map(ExecOutcome::Exited);
                    ExecControl::Continue
                }
                Ok(Some(ChannelMsg::ExitSignal { signal_name, .. })) => {
                    exit = Some(ExecOutcome::Signaled(format!("{signal_name:?}")));
                    ExecControl::Continue
                }
                // Eof is not the end: `exit-status` may still follow, and Close ends it.
                Ok(Some(_)) => ExecControl::Continue,
            };
            match control {
                ExecControl::Continue => {}
                ExecControl::Stop => {
                    let _ = channel.close().await;
                    break ExecOutcome::Stopped;
                }
                ExecControl::NeedSecret => {
                    if let Some(stopped) = answer(&mut channel, secret, &mut deadline).await {
                        break stopped;
                    }
                }
            }
        };
        Ok(ExecResult {
            stdout: out.finish(),
            stderr: err.finish(),
            outcome,
        })
    }
}

/// Fetches the secret and writes it to the command's stdin. Returns the outcome
/// when the run ends here: no secret, or the write failed. The wait for the
/// answer is added to `deadline`, so a person typing is not a timeout.
async fn answer(
    channel: &mut russh::Channel<russh::client::Msg>,
    secret: &mut (dyn FnMut() -> SecretFuture + Send),
    deadline: &mut Instant,
) -> Option<ExecOutcome> {
    let asked = Instant::now();
    let given = secret().await;
    *deadline += asked.elapsed();
    let Some(bytes) = given else {
        let _ = channel.close().await;
        return Some(ExecOutcome::Stopped);
    };
    // The bytes are dropped (and zeroed) right after the write; nothing here logs them.
    if channel.data(bytes.as_slice()).await.is_err() {
        return Some(ExecOutcome::Unknown);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_tail_keeps_everything_under_the_limit() {
        let mut h = HeadTail::new(10);
        h.push(b"abc");
        h.push(b"def");
        let c = h.finish();
        assert_eq!([c.head.clone(), c.tail.clone()].concat(), b"abcdef");
        assert_eq!(c.omitted, 0);
    }

    #[test]
    fn head_tail_counts_what_it_drops_across_chunks() {
        let mut h = HeadTail::new(6);
        for chunk in [&b"abcd"[..], b"efgh", b"ijkl"] {
            h.push(chunk);
        }
        let c = h.finish();
        assert_eq!(c.head, b"abc");
        assert_eq!(c.tail, b"jkl");
        assert_eq!(c.total(), 12);
    }

    #[test]
    fn head_tail_with_a_zero_limit_keeps_nothing_and_counts_all() {
        let mut h = HeadTail::new(0);
        h.push(b"abc");
        let c = h.finish();
        assert!(c.head.is_empty() && c.tail.is_empty());
        assert_eq!(c.omitted, 3);
    }
}
