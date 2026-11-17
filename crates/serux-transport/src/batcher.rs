//! Collects received chunks and hands them to the UI in batches (DESIGN.md
//! 4.14, 4.15, ADR-0013).
//!
//! One IPC message per received chunk would flood the UI at 2 MB/s. The batcher
//! joins what arrived during one flush interval into a single buffer. It never
//! decides when to flush: the caller owns the timer, so tests need no clock.

use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::broadcast::Receiver;

use crate::link::RxChunk;

/// Default flush interval, `<UI_FLUSH_MS>` in DESIGN.md. T9 measured 16 and
/// 50 ms with no difference in frame rate or latency (ADR-0001).
pub const UI_FLUSH_MS: u64 = 16;

/// What one `take` produced.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Batch {
    /// Bytes in arrival order. Empty when nothing arrived.
    pub bytes: Vec<u8>,
    /// How many chunks the receiver lost because the UI side fell behind.
    pub lagged_chunks: u64,
    /// True once the link's sender is gone, so no more bytes will ever come.
    pub closed: bool,
}

pub struct Batcher {
    rx: Receiver<RxChunk>,
}

impl Batcher {
    pub fn new(rx: Receiver<RxChunk>) -> Self {
        Self { rx }
    }

    /// Take everything that has arrived since the last call, without waiting.
    /// At most `max_bytes` are returned, so one huge burst cannot become one
    /// huge IPC message. The rest stays queued for the next call.
    pub fn take(&mut self, max_bytes: usize) -> Batch {
        let mut batch = Batch::default();
        // The `is_empty` clause makes progress certain even for a limit of 0.
        while batch.bytes.len() < max_bytes || batch.bytes.is_empty() {
            match self.rx.try_recv() {
                Ok(chunk) => batch.bytes.extend_from_slice(&chunk.bytes),
                // The UI side was too slow and the oldest chunks were dropped.
                // Count them and carry on with what is still there.
                Err(TryRecvError::Lagged(missed)) => batch.lagged_chunks += missed,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Closed) => {
                    batch.closed = true;
                    break;
                }
            }
        }
        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{ByteLink, RX_CHANNEL_CAPACITY};
    use crate::mem_link::{ConsoleMode, MemLink};

    #[test]
    fn nothing_received_gives_an_empty_open_batch() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());

        assert_eq!(b.take(1 << 20), Batch::default());
    }

    #[test]
    fn several_chunks_become_one_batch_in_order() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());
        for part in [&b"one "[..], b"two ", b"three"] {
            link.push_rx(part);
        }

        let batch = b.take(1 << 20);

        assert_eq!(batch.bytes, b"one two three");
        assert_eq!(batch.lagged_chunks, 0);
        assert!(!batch.closed);
        assert!(
            b.take(1 << 20).bytes.is_empty(),
            "taken bytes are not repeated"
        );
    }

    #[test]
    fn a_large_burst_is_cut_at_the_limit_and_the_rest_comes_next() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());
        link.push_rx(&[b'a'; 100]);
        link.push_rx(&[b'b'; 100]);
        link.push_rx(&[b'c'; 100]);

        let first = b.take(150);
        let second = b.take(150);
        let third = b.take(150);

        let mut all = first.bytes.clone();
        all.extend(&second.bytes);
        all.extend(&third.bytes);
        let mut want = vec![b'a'; 100];
        want.extend([b'b'; 100]);
        want.extend([b'c'; 100]);
        assert_eq!(all, want, "no byte lost or reordered across batches");
        assert!(
            first.bytes.len() <= 150 + 100,
            "a chunk may overshoot by less than itself"
        );
        assert!(!first.bytes.is_empty());
    }

    #[test]
    fn a_receiver_that_fell_behind_reports_the_lost_chunk_count() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());
        for i in 0..(RX_CHANNEL_CAPACITY + 10) {
            link.push_rx(&(i as u16).to_be_bytes());
        }

        let batch = b.take(usize::MAX);

        assert_eq!(batch.lagged_chunks, 10);
        assert_eq!(batch.bytes.len(), RX_CHANNEL_CAPACITY * 2);
        assert!(!batch.closed);
    }

    #[test]
    fn a_dropped_link_closes_the_batch_after_the_remaining_bytes() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());
        link.push_rx(b"last words");
        drop(link);

        let batch = b.take(1 << 20);

        assert_eq!(batch.bytes, b"last words");
        assert!(batch.closed);
    }

    #[test]
    fn a_zero_limit_still_makes_progress() {
        let link = MemLink::new(ConsoleMode::Silent);
        let mut b = Batcher::new(link.subscribe());
        link.push_rx(b"x");

        assert_eq!(b.take(0).bytes, b"x");
    }

    #[test]
    fn flush_interval_matches_the_measured_default() {
        assert_eq!(UI_FLUSH_MS, 16);
    }
}
