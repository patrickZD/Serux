//! Bounded, non-blocking queue between a connection's read loop and the log
//! writers (DESIGN.md 4.5, AC-51).
//!
//! The read loop calls `submit`, which never waits for the disk. A separate
//! task calls `drain` to write queued frames. When the queue is full, new
//! chunks are dropped and counted, and the next `drain` writes one `log.gap`
//! event that says how many bytes are missing.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::Mutex;

use serux_types::event::{Actor, EventType};
use serux_types::frame::{Direction, Stream};
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;

use crate::events::{EventDraft, EventWriter};
use crate::frame_codec::exec_frame;
use crate::frame_writer::FrameWriter;
use crate::StoreError;

/// Default queue limit, `<LOG_QUEUE_BYTES>` in DESIGN.md.
pub const LOG_QUEUE_BYTES: usize = 8 * 1024 * 1024;

/// What happened to a submitted chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Submit {
    Queued,
    /// The queue was full. The chunk is gone and counted in the next gap.
    Dropped,
}

/// Bytes that are missing from the log, as written into `log.gap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    pub dropped_bytes: u64,
    pub dropped_chunks: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DrainReport {
    pub frames_written: usize,
    /// Set when a `log.gap` event was written. The caller raises the alarm.
    pub gap: Option<Gap>,
}

pub struct Recorder {
    connection: ConnectionId,
    limit: usize,
    state: Mutex<State>,
}

struct State {
    items: VecDeque<Item>,
    queued_bytes: usize,
    dropped_bytes: u64,
    dropped_chunks: u64,
}

/// Lock a mutex, recovering the data if a thread panicked while holding it.
/// The state is plain counters and a queue, so it stays consistent.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

enum Item {
    Data {
        dir: Direction,
        ts: OffsetDateTime,
        bytes: Vec<u8>,
    },
    /// Only the fact that a credential went through. Its bytes are never held here.
    Secret { dir: Direction, ts: OffsetDateTime },
    /// Output of one SSH exec action. It shares the queue and the file with the
    /// terminal bytes, so the log keeps one order (T128).
    Exec {
        action: String,
        stream: Stream,
        ts: OffsetDateTime,
        bytes: Vec<u8>,
    },
}

impl Recorder {
    pub fn new(connection: ConnectionId) -> Self {
        Self::with_limit(connection, LOG_QUEUE_BYTES)
    }

    pub fn with_limit(connection: ConnectionId, limit: usize) -> Self {
        Self {
            connection,
            limit,
            state: Mutex::new(State {
                items: VecDeque::new(),
                queued_bytes: 0,
                dropped_bytes: 0,
                dropped_chunks: 0,
            }),
        }
    }

    /// Queue bytes for the log. Never blocks on the disk and never fails.
    pub fn submit(&self, dir: Direction, ts: OffsetDateTime, bytes: &WriteBytes) -> Submit {
        // A secret is stored as a marker only: its bytes are never copied here,
        // and its length does not count against the queue (RL-03).
        if bytes.is_secret() {
            lock(&self.state).items.push_back(Item::Secret { dir, ts });
            return Submit::Queued;
        }
        let data = bytes.as_slice();
        if data.is_empty() {
            return Submit::Queued;
        }
        let mut state = lock(&self.state);
        if state.queued_bytes.saturating_add(data.len()) > self.limit {
            state.dropped_bytes += data.len() as u64;
            state.dropped_chunks += 1;
            return Submit::Dropped;
        }
        state.queued_bytes += data.len();
        state.items.push_back(Item::Data {
            dir,
            ts,
            bytes: data.to_vec(),
        });
        Submit::Queued
    }

    /// Queue a chunk of exec output. Same limits as `submit`: it never waits for
    /// the disk, and a chunk that does not fit is dropped and counted in the gap.
    pub fn submit_exec(
        &self,
        action: &str,
        stream: Stream,
        ts: OffsetDateTime,
        bytes: &[u8],
    ) -> Submit {
        if bytes.is_empty() {
            return Submit::Queued;
        }
        let mut state = lock(&self.state);
        if state.queued_bytes.saturating_add(bytes.len()) > self.limit {
            state.dropped_bytes += bytes.len() as u64;
            state.dropped_chunks += 1;
            return Submit::Dropped;
        }
        state.queued_bytes += bytes.len();
        state.items.push_back(Item::Exec {
            action: action.to_owned(),
            stream,
            ts,
            bytes: bytes.to_vec(),
        });
        Submit::Queued
    }

    /// Write everything queued, then one `log.gap` event if bytes were dropped
    /// Write everything queued, then one `log.gap` event if bytes were dropped
    /// since the last drain. The event marks that the log is missing bytes in
    /// this window. It does not say exactly where.
    pub fn drain<W: Write>(
        &self,
        frames: &mut FrameWriter,
        events: &mut EventWriter<W>,
        now: OffsetDateTime,
    ) -> Result<DrainReport, StoreError> {
        // Take the queue and the counters under the lock, then write without
        // it, so `submit` is never held up by the disk.
        let (items, gap) = {
            let mut state = lock(&self.state);
            let items = std::mem::take(&mut state.items);
            state.queued_bytes = 0;
            let gap = (state.dropped_chunks > 0).then_some(Gap {
                dropped_bytes: state.dropped_bytes,
                dropped_chunks: state.dropped_chunks,
            });
            state.dropped_bytes = 0;
            state.dropped_chunks = 0;
            (items, gap)
        };
        let mut written = 0;
        let mut pending = items.into_iter();
        let result = write_items(frames, &mut pending, &mut written)
            .and_then(|()| gap.map_or(Ok(()), |g| self.write_gap(events, now, g)));
        if let Err(e) = result {
            // Put back what was not written, and the gap not yet reported.
            let mut state = lock(&self.state);
            let rest: Vec<Item> = pending.collect();
            state.queued_bytes += rest.iter().map(item_len).sum::<usize>();
            for item in rest.into_iter().rev() {
                state.items.push_front(item);
            }
            if let Some(g) = gap {
                state.dropped_bytes += g.dropped_bytes;
                state.dropped_chunks += g.dropped_chunks;
            }
            return Err(e);
        }
        Ok(DrainReport {
            frames_written: written,
            gap,
        })
    }

    fn write_gap<W: Write>(
        &self,
        events: &mut EventWriter<W>,
        now: OffsetDateTime,
        gap: Gap,
    ) -> Result<(), StoreError> {
        events
            .append(EventDraft {
                ts: now,
                event_type: EventType::LogGap,
                actor: Actor::System,
                connection_id: Some(self.connection.clone()),
                action_id: None,
                payload: serde_json::json!({
                    "dropped_bytes": gap.dropped_bytes,
                    "dropped_chunks": gap.dropped_chunks,
                }),
            })
            .map(|_| ())
    }
}

fn item_len(item: &Item) -> usize {
    match item {
        Item::Data { bytes, .. } | Item::Exec { bytes, .. } => bytes.len(),
        Item::Secret { .. } => 0,
    }
}

fn write_items(
    frames: &mut FrameWriter,
    pending: &mut std::collections::vec_deque::IntoIter<Item>,
    written: &mut usize,
) -> Result<(), StoreError> {
    // `peek`-style: only consume an item once it has been written.
    while let Some(item) = pending.next() {
        let result = match &item {
            Item::Data { dir, ts, bytes } => {
                frames.write_bytes(*dir, *ts, &WriteBytes::Plain(bytes.clone()))
            }
            Item::Secret { dir, ts } => {
                frames.write_bytes(*dir, *ts, &WriteBytes::secret(Vec::new()))
            }
            Item::Exec {
                action,
                stream,
                ts,
                bytes,
            } => frames.write_frame(&exec_frame(action, *stream, *ts, bytes)),
        };
        if let Err(e) = result {
            // Hand the unwritten item back to the caller's queue.
            let mut rest: VecDeque<Item> = VecDeque::new();
            rest.push_back(item);
            rest.extend(pending.by_ref());
            *pending = rest.into_iter();
            return Err(e);
        }
        *written += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{decode_body, read_frames};
    use crate::hash_chain::{verify, GENESIS_HASH};
    use crate::testutil::TempDir;
    use serux_types::event::AuditEvent;
    use serux_types::ids::SessionId;
    use std::io;
    use time::macros::datetime;

    fn ts() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05 UTC)
    }

    fn conn() -> ConnectionId {
        "com:thor-a".parse().unwrap()
    }

    fn sid() -> SessionId {
        SessionId::new("a1b2c3").unwrap()
    }

    fn plain(n: usize) -> WriteBytes {
        WriteBytes::Plain(vec![b'x'; n])
    }

    fn events_into(buf: &mut Vec<u8>) -> EventWriter<&mut Vec<u8>> {
        EventWriter::from_parts(buf, sid(), 0, GENESIS_HASH.to_owned())
    }

    fn event_lines(buf: &[u8]) -> Vec<AuditEvent> {
        std::str::from_utf8(buf)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn recording_exec_output_is_kept_in_order_among_terminal_frames() {
        let dir = TempDir::new();
        let path = dir.path().join("conn.jsonl");
        let mut frames = FrameWriter::open(&path).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 1000);
        rec.submit(Direction::Rx, ts(), &WriteBytes::Plain(b"term".to_vec()));
        rec.submit_exec("a1", Stream::Stdout, ts(), b"out");
        rec.submit_exec("a1", Stream::Stderr, ts(), b"err");
        rec.submit(Direction::Rx, ts(), &WriteBytes::Plain(b"more".to_vec()));

        rec.drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let got = read_frames(&text).unwrap().frames;
        let tags: Vec<_> = got.iter().map(|f| f.stream).collect();
        assert_eq!(
            tags,
            [None, Some(Stream::Stdout), Some(Stream::Stderr), None]
        );
        let output =
            crate::action_output::read_action_output(text.as_bytes(), "a1", 0, 100).unwrap();
        assert_eq!(output.bytes, b"outerr");
    }

    #[test]
    fn exec_output_that_does_not_fit_is_dropped_and_counted_like_terminal_bytes() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("conn.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 4);
        assert_eq!(
            rec.submit_exec("a1", Stream::Stdout, ts(), b"abcdef"),
            Submit::Dropped
        );

        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(report.gap.map(|g| g.dropped_bytes), Some(6));
    }

    #[test]
    fn queued_chunks_are_written_in_order_and_no_gap_is_reported() {
        let dir = TempDir::new();
        let path = dir.path().join("conn.jsonl");
        let mut frames = FrameWriter::open(&path).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 1000);
        for part in [&b"one"[..], b"two", b"three"] {
            assert_eq!(
                rec.submit(Direction::Rx, ts(), &WriteBytes::Plain(part.to_vec())),
                Submit::Queued
            );
        }

        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(
            report,
            DrainReport {
                frames_written: 3,
                gap: None
            }
        );
        let got = read_frames(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let bytes: Vec<Vec<u8>> = got
            .frames
            .iter()
            .map(|f| decode_body(&f.body).unwrap().unwrap())
            .collect();
        assert_eq!(bytes, [b"one".to_vec(), b"two".to_vec(), b"three".to_vec()]);
        assert!(buf.is_empty(), "no gap, so no event");
    }

    #[test]
    fn overflow_drops_the_chunk_and_one_gap_event_carries_the_count() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 100);

        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(60)), Submit::Queued);
        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(60)), Submit::Dropped);
        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(10)), Submit::Queued);
        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(report.frames_written, 2);
        assert_eq!(
            report.gap,
            Some(Gap {
                dropped_bytes: 60,
                dropped_chunks: 1
            })
        );
        let events = event_lines(&buf);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_type, EventType::LogGap);
        assert_eq!(events[0].actor, Actor::System);
        assert_eq!(events[0].connection_id, Some(conn()));
        assert_eq!(events[0].payload["dropped_bytes"], 60);
        assert_eq!(events[0].payload["dropped_chunks"], 1);
    }

    /// AC-51: with the writer stalled, the read loop keeps going, and the gap
    /// is reported once with the exact number of lost bytes.
    #[test]
    fn a_stalled_writer_never_blocks_the_read_loop_and_the_gap_is_exact() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 1000);

        let mut queued = 0;
        let mut dropped = 0;
        for _ in 0..10_000 {
            match rec.submit(Direction::Rx, ts(), &plain(100)) {
                Submit::Queued => queued += 1,
                Submit::Dropped => dropped += 1,
            }
        }
        assert_eq!((queued, dropped), (10, 9_990));

        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(
            report.gap,
            Some(Gap {
                dropped_bytes: 999_000,
                dropped_chunks: 9_990
            })
        );
        assert_eq!(event_lines(&buf).len(), 1, "log.gap appears once");
    }

    #[test]
    fn a_reported_gap_is_not_reported_again() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 10);
        rec.submit(Direction::Rx, ts(), &plain(50));

        {
            let mut ev = events_into(&mut buf);
            assert!(rec.drain(&mut frames, &mut ev, ts()).unwrap().gap.is_some());
            assert_eq!(rec.drain(&mut frames, &mut ev, ts()).unwrap().gap, None);
        }
        assert_eq!(event_lines(&buf).len(), 1);
        assert_eq!(verify(std::str::from_utf8(&buf).unwrap()), Ok(()));
    }

    #[test]
    fn the_queue_has_room_again_after_a_drain() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 100);
        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(100)), Submit::Queued);
        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(1)), Submit::Dropped);
        rec.drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(100)), Submit::Queued);
    }

    #[test]
    fn a_chunk_larger_than_the_whole_queue_is_dropped_and_counted() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 100);

        assert_eq!(
            rec.submit(Direction::Rx, ts(), &plain(101)),
            Submit::Dropped
        );
        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(report.frames_written, 0);
        assert_eq!(
            report.gap,
            Some(Gap {
                dropped_bytes: 101,
                dropped_chunks: 1
            })
        );
    }

    #[test]
    fn a_secret_is_logged_as_a_redacted_frame_and_costs_no_queue_space_for_its_length() {
        let dir = TempDir::new();
        let path = dir.path().join("c.jsonl");
        let mut frames = FrameWriter::open(&path).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 100);
        let secret = WriteBytes::secret(vec![b'S'; 10_000]);

        assert_eq!(rec.submit(Direction::Tx, ts(), &secret), Submit::Queued);
        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(
            report,
            DrainReport {
                frames_written: 1,
                gap: None
            }
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("secret_redacted"));
        assert!(
            !text.contains('S'),
            "no byte of the secret may reach the file: {text}"
        );
    }

    #[test]
    fn an_empty_chunk_is_ignored() {
        let dir = TempDir::new();
        let path = dir.path().join("c.jsonl");
        let mut frames = FrameWriter::open(&path).unwrap();
        let mut buf = Vec::new();
        let rec = Recorder::with_limit(conn(), 100);

        assert_eq!(rec.submit(Direction::Rx, ts(), &plain(0)), Submit::Queued);
        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();

        assert_eq!(report.frames_written, 0);
        assert_eq!(std::fs::read(&path).unwrap(), b"");
    }

    struct FailingSink;

    impl Write for FailingSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_gap_that_could_not_be_written_is_kept_for_the_next_drain() {
        let dir = TempDir::new();
        let mut frames = FrameWriter::open(&dir.path().join("c.jsonl")).unwrap();
        let rec = Recorder::with_limit(conn(), 10);
        rec.submit(Direction::Rx, ts(), &plain(50));

        let mut broken = EventWriter::from_parts(FailingSink, sid(), 0, GENESIS_HASH.to_owned());
        assert!(rec.drain(&mut frames, &mut broken, ts()).is_err());

        let mut buf = Vec::new();
        let report = rec
            .drain(&mut frames, &mut events_into(&mut buf), ts())
            .unwrap();
        assert_eq!(
            report.gap,
            Some(Gap {
                dropped_bytes: 50,
                dropped_chunks: 1
            })
        );
    }
}
