//! In-memory `ByteLink` with a scriptable fake console (DESIGN.md 4.4, 8).
//!
//! Tests use it instead of a serial port or an SSH server. It never blocks on
//! its subscribers: `broadcast::Sender::send` drops the oldest chunk for a
//! receiver that has fallen behind.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

use crate::link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};

/// What the fake console does with bytes written to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleMode {
    /// Say nothing. Tests inject output with `push_rx`.
    Silent,
    /// Send every written byte straight back, like a terminal with echo on.
    Echo,
}

/// Lock a mutex, recovering the data if another thread panicked while holding
/// it. The guarded values are plain data, so they stay usable.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct MemLink {
    tx: broadcast::Sender<RxChunk>,
    open: AtomicBool,
    mode: Mutex<ConsoleMode>,
    /// Everything written to the link, secrets included, for assertions.
    written: Mutex<Vec<u8>>,
}

impl MemLink {
    pub fn new(mode: ConsoleMode) -> Arc<Self> {
        let (tx, _) = broadcast::channel(RX_CHANNEL_CAPACITY);
        Arc::new(Self {
            tx,
            open: AtomicBool::new(true),
            mode: Mutex::new(mode),
            written: Mutex::new(Vec::new()),
        })
    }

    /// Inject bytes as if the device had sent them. Returns how many
    /// subscribers received the chunk. Never blocks.
    pub fn push_rx(&self, bytes: &[u8]) -> usize {
        self.push_rx_at(OffsetDateTime::now_utc(), bytes)
    }

    /// Inject bytes with an explicit timestamp.
    pub fn push_rx_at(&self, ts: OffsetDateTime, bytes: &[u8]) -> usize {
        // `send` fails only when nobody is subscribed, which is not an error here.
        self.tx
            .send(RxChunk {
                ts,
                bytes: Arc::from(bytes),
            })
            .unwrap_or(0)
    }

    /// Simulate the cable being pulled or the connection dropping.
    pub fn disconnect(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    /// Simulate the link coming back.
    pub fn reconnect(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    pub fn set_mode(&self, mode: ConsoleMode) {
        *lock(&self.mode) = mode;
    }

    /// Everything written so far, in order.
    pub fn written(&self) -> Vec<u8> {
        lock(&self.written).clone()
    }
}

impl ByteLink for MemLink {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        if !self.open.load(Ordering::SeqCst) {
            return Err(LinkError::Closed);
        }
        lock(&self.written).extend_from_slice(bytes.as_slice());
        // A credential is sent but never reflected back (RL-03).
        if !bytes.is_secret() && *lock(&self.mode) == ConsoleMode::Echo {
            self.push_rx(bytes.as_slice());
        }
        Ok(())
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.tx.subscribe()
    }

    fn state(&self) -> LinkState {
        if self.open.load(Ordering::SeqCst) {
            LinkState::Open
        } else {
            LinkState::Closed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;
    use tokio::sync::broadcast::error::TryRecvError;

    fn bytes_of(c: &RxChunk) -> Vec<u8> {
        c.bytes.to_vec()
    }

    #[test]
    fn a_new_link_is_open() {
        assert_eq!(MemLink::new(ConsoleMode::Silent).state(), LinkState::Open);
    }

    #[test]
    fn injected_bytes_reach_every_subscriber_with_the_given_timestamp() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut a = link.subscribe();
        let mut b = link.subscribe();
        let ts = datetime!(2026-11-17 13:04:05 UTC);

        assert_eq!(link.push_rx_at(ts, b"login: "), 2);

        for rx in [&mut a, &mut b] {
            let chunk = rx.try_recv().unwrap();
            assert_eq!(bytes_of(&chunk), b"login: ");
            assert_eq!(chunk.ts, ts);
        }
    }

    #[test]
    fn push_with_no_subscriber_is_fine_and_does_not_block() {
        let link = MemLink::new(ConsoleMode::Silent);

        assert_eq!(link.push_rx(b"nobody is listening"), 0);
    }

    #[test]
    fn a_subscriber_only_sees_bytes_from_after_it_subscribed() {
        let link = MemLink::new(ConsoleMode::Silent);
        link.push_rx(b"early");
        let mut rx = link.subscribe();
        link.push_rx(b"late");

        assert_eq!(bytes_of(&rx.try_recv().unwrap()), b"late");
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }

    #[test]
    fn echo_mode_sends_written_bytes_back_and_records_them() {
        let link = MemLink::new(ConsoleMode::Echo);
        let mut rx = link.subscribe();
        link.write(WriteBytes::Plain(b"ls\r".to_vec())).unwrap();

        assert_eq!(bytes_of(&rx.try_recv().unwrap()), b"ls\r");
        assert_eq!(link.written(), b"ls\r");
    }

    #[test]
    fn a_secret_is_written_to_the_device_but_never_echoed() {
        let link = MemLink::new(ConsoleMode::Echo);
        let mut rx = link.subscribe();
        link.write(WriteBytes::secret(b"hunter2\r".to_vec()))
            .unwrap();

        // A real console does not echo a password, and a link must not
        // reflect one into the receive stream (RL-03).
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(link.written(), b"hunter2\r");
    }

    #[test]
    fn silent_mode_records_writes_without_replying() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut rx = link.subscribe();
        link.write(WriteBytes::Plain(b"x".to_vec())).unwrap();

        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
        assert_eq!(link.written(), b"x");
    }

    #[test]
    fn disconnect_closes_the_link_and_writes_fail_without_panicking() {
        let link = MemLink::new(ConsoleMode::Echo);
        link.disconnect();

        assert_eq!(link.state(), LinkState::Closed);
        assert_eq!(
            link.write(WriteBytes::Plain(b"x".to_vec())),
            Err(LinkError::Closed)
        );
        assert_eq!(link.written(), b"");
    }

    #[test]
    fn reconnect_reopens_the_link() {
        let link = MemLink::new(ConsoleMode::Echo);
        link.disconnect();
        link.reconnect();

        assert_eq!(link.state(), LinkState::Open);
        assert!(link.write(WriteBytes::Plain(b"x".to_vec())).is_ok());
    }

    #[test]
    fn a_stalled_subscriber_loses_old_chunks_and_never_blocks_the_sender() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut stalled = link.subscribe();
        let total = RX_CHANNEL_CAPACITY * 3;
        for i in 0..total {
            link.push_rx(&(i as u32).to_be_bytes());
        }

        // The sender finished all pushes. The slow receiver is told how many
        // it missed, then continues from the oldest chunk still held.
        match stalled.try_recv() {
            Err(TryRecvError::Lagged(missed)) => {
                assert_eq!(missed as usize, total - RX_CHANNEL_CAPACITY)
            }
            other => panic!("expected Lagged, got {other:?}"),
        }
        let first_kept = stalled.try_recv().unwrap();
        assert_eq!(
            u32::from_be_bytes(first_kept.bytes[..4].try_into().unwrap()) as usize,
            total - RX_CHANNEL_CAPACITY
        );
    }

    #[test]
    fn set_mode_changes_how_later_writes_are_answered() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut rx = link.subscribe();
        link.set_mode(ConsoleMode::Echo);
        link.write(WriteBytes::Plain(b"a".to_vec())).unwrap();

        assert_eq!(bytes_of(&rx.try_recv().unwrap()), b"a");
    }

    #[test]
    fn the_link_is_usable_through_the_trait_object() {
        let link: Arc<dyn ByteLink> = MemLink::new(ConsoleMode::Echo);

        assert_eq!(link.state(), LinkState::Open);
    }
}
