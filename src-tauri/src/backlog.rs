//! The bounded memory of a connection's recent received bytes, kept so a window
//! that reloads can be shown what it missed (DESIGN.md 4.14.3).
//!
//! It holds raw received bytes with the time of the chunk each came from, not
//! display bytes, so the new window can show them in whatever view it has now.
//! It is memory only: not written to disk, and not the session record, which is
//! `conn-<id>.jsonl` and keeps everything (RL-16).
//!
//! It is bounded and never blocks: when full, the oldest bytes go, and the ring
//! remembers that some were lost so the window can say so (RL-05).

use std::collections::VecDeque;

use time::OffsetDateTime;

/// How much is kept per connection (`<BACKLOG_BYTES>`).
pub const BACKLOG_BYTES: usize = 256 * 1024;

/// One piece of received bytes and when it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub ts: OffsetDateTime,
    /// Raw bytes from the device (RL-16).
    pub bytes: Vec<u8>,
    /// What the window showed for these bytes (fold applied, view filtered).
    /// Empty when nothing was shown (e.g. a closed batch).
    pub display: Vec<u8>,
}

/// What the new window is given: the pieces still held, in arrival order, and
/// whether older ones were dropped to make room.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Backlog {
    pub pieces: Vec<Piece>,
    /// True if bytes older than the first piece were dropped.
    pub truncated: bool,
}

#[derive(Debug)]
pub struct Ring {
    pieces: VecDeque<Piece>,
    held: usize,
    limit: usize,
    truncated: bool,
}

impl Ring {
    pub fn new(limit: usize) -> Self {
        Self {
            pieces: VecDeque::new(),
            held: 0,
            limit,
            truncated: false,
        }
    }

    /// Add bytes at the end. Empty input is ignored. If the total would pass the
    /// limit, the oldest bytes are dropped, cutting a piece in two if need be,
    /// and the ring remembers that it lost some.
    pub fn push(&mut self, ts: OffsetDateTime, bytes: &[u8], display: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        // A single piece bigger than the whole ring keeps only its tail.
        let (bytes, display) = if bytes.len() > self.limit {
            self.truncated = true;
            let skip = bytes.len() - self.limit;
            // The display bytes no longer correspond to the truncated raw
            // bytes, so clear them; reattach will fall back to render(raw).
            (&bytes[skip..], &[] as &[u8])
        } else {
            (bytes, display)
        };
        self.pieces.push_back(Piece {
            ts,
            bytes: bytes.to_vec(),
            display: display.to_vec(),
        });
        self.held += bytes.len();
        self.evict();
    }

    fn evict(&mut self) {
        while self.held > self.limit {
            let over = self.held - self.limit;
            let Some(front) = self.pieces.front_mut() else {
                break;
            };
            self.truncated = true;
            if front.bytes.len() <= over {
                self.held -= front.bytes.len();
                self.pieces.pop_front();
            } else {
                front.bytes.drain(..over);
                // The display bytes no longer correspond to the truncated raw
                // bytes; clear them so the window re-renders from raw instead.
                front.display.clear();
                self.held -= over;
            }
        }
    }

    /// Everything held now, oldest first. The ring keeps its content: asking
    /// does not empty it, so a second reload is shown the same history.
    pub fn snapshot(&self) -> Backlog {
        Backlog {
            pieces: self.pieces.iter().cloned().collect(),
            truncated: self.truncated,
        }
    }

    /// Bytes held now.
    pub fn len(&self) -> usize {
        self.held
    }

    pub fn is_empty(&self) -> bool {
        self.held == 0
    }
}

impl Default for Ring {
    fn default() -> Self {
        Self::new(BACKLOG_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn at(second: u8) -> OffsetDateTime {
        datetime!(2026-11-19 10:00:00 UTC)
            .replace_second(second)
            .unwrap()
    }

    fn joined(b: &Backlog) -> Vec<u8> {
        b.pieces.iter().flat_map(|p| p.bytes.clone()).collect()
    }

    #[test]
    fn it_keeps_what_was_pushed_in_arrival_order_with_each_time() {
        let mut ring = Ring::new(100);

        ring.push(at(1), b"one ", b"one ");
        ring.push(at(2), b"two", b"two");

        let got = ring.snapshot();
        assert_eq!(joined(&got), b"one two");
        assert_eq!(got.pieces[0].ts, at(1));
        assert_eq!(got.pieces[1].ts, at(2));
        assert!(!got.truncated);
    }

    #[test]
    fn an_empty_ring_gives_an_empty_untruncated_backlog() {
        let ring = Ring::new(10);

        assert_eq!(ring.snapshot(), Backlog::default());
        assert!(ring.is_empty());
    }

    #[test]
    fn empty_input_is_not_stored() {
        let mut ring = Ring::new(10);

        ring.push(at(1), b"", b"");

        assert!(ring.snapshot().pieces.is_empty());
    }

    #[test]
    fn it_never_holds_more_than_its_limit() {
        let mut ring = Ring::new(10);

        for i in 0..50u8 {
            ring.push(at(i % 59), &[i; 3], &[i; 3]);
        }

        assert!(ring.len() <= 10);
        assert_eq!(joined(&ring.snapshot()).len(), ring.len());
    }

    #[test]
    fn when_full_the_oldest_bytes_go_and_the_newest_stay() {
        let mut ring = Ring::new(6);

        ring.push(at(1), b"AAAA", b"AAAA");
        ring.push(at(2), b"BBBB", b"BBBB");

        let got = ring.snapshot();
        assert_eq!(joined(&got), b"AABBBB");
        assert!(
            got.truncated,
            "the window must be able to say bytes were lost"
        );
    }

    #[test]
    fn a_piece_is_cut_where_the_limit_falls_and_keeps_its_time() {
        let mut ring = Ring::new(5);

        ring.push(at(1), b"abcdef", b"abcdef"); // bigger than the ring: only the tail stays

        let got = ring.snapshot();
        assert_eq!(joined(&got), b"bcdef");
        assert_eq!(got.pieces[0].ts, at(1));
        assert!(got.truncated);
    }

    #[test]
    fn cutting_the_front_piece_keeps_the_time_of_what_remains() {
        let mut ring = Ring::new(6);
        ring.push(at(1), b"1234", b"1234");
        ring.push(at(2), b"56", b"56");
        ring.push(at(3), b"78", b"78");

        let got = ring.snapshot();

        assert_eq!(joined(&got), b"345678");
        assert_eq!(
            got.pieces[0].ts,
            at(1),
            "the cut piece still came at second 1"
        );
        assert_eq!(got.pieces[0].bytes, b"34");
    }

    #[test]
    fn it_is_not_truncated_until_something_is_actually_dropped() {
        let mut ring = Ring::new(4);

        ring.push(at(1), b"abcd", b"abcd");

        assert!(!ring.snapshot().truncated, "exactly full is not a loss");
        ring.push(at(2), b"e", b"e");
        assert!(ring.snapshot().truncated);
    }

    #[test]
    fn asking_does_not_empty_it_so_a_second_reload_sees_the_same_history() {
        let mut ring = Ring::new(100);
        ring.push(at(1), b"history", b"history");

        let first = ring.snapshot();
        let second = ring.snapshot();

        assert_eq!(first, second);
        assert_eq!(joined(&second), b"history");
    }

    #[test]
    fn it_keeps_raw_bytes_including_ones_that_are_not_text() {
        let mut ring = Ring::new(100);
        let raw = [0x00, 0xff, 0xfe, 0x80, b'a', 0x1b, b'[', b'2', b'J'];

        ring.push(at(1), &raw, &raw);

        assert_eq!(joined(&ring.snapshot()), raw);
    }

    #[test]
    fn the_default_limit_is_the_documented_one() {
        assert_eq!(BACKLOG_BYTES, 256 * 1024);
        let mut ring = Ring::default();
        ring.push(
            at(1),
            &vec![7u8; BACKLOG_BYTES + 10],
            &vec![7u8; BACKLOG_BYTES + 10],
        );

        assert_eq!(ring.len(), BACKLOG_BYTES);
    }
}
