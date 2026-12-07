//! The backend's own copy of what each open connection shows (T62, DESIGN.md
//! 4.5, ADR-0009).
//!
//! Every open connection gets one `TermModel`: a `LineLog` (readable lines, the
//! newest `SCROLLBACK_LINES` of them) and an `Emulator` (the screen), both fed
//! by a task that subscribes to the link on its own. The task never shares a
//! loop with the recording pump or the screen stream, so a slow reader cannot
//! slow the link and a slow disk cannot slow the model (RL-05, RL-06). When the
//! task falls behind, the broadcast channel drops the oldest chunks and the
//! count is kept on the model.
//!
//! Reads are per device. A connection is named together with the device that
//! asks, and a connection of another device gets the same `NotThisDevice` as one
//! that does not exist, so the answer does not tell whether it exists. A read
//! takes the model lock only to copy the lines or the screen it needs and lets go
//! at once (DESIGN.md 4.9.11).
//!
//! What the model stores is device output: untrusted text, kept as received. It
//! is not redacted here. The reader that hands it to a model must redact first.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serux_term::encoding::{DisplayFilter, View};
use serux_term::line_log::{Charset, LineLog};
use serux_term::{new_emulator, Emulator, ScreenSnapshot, SizeError};
use serux_transport::{Batcher, ByteLink, LinkState};
use time::OffsetDateTime;

/// Size of the model's screen until the window reports its own.
pub const DEFAULT_ROWS: u16 = 24;
pub const DEFAULT_COLS: u16 = 80;

/// How long the subscriber waits for bytes before it looks at its stop flag.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Largest piece taken from the link in one go.
const TAKE_BYTES: usize = 256 * 1024;

/// Bytes fed under one hold of the model lock. A reader waits for one slice at
/// most, not for a whole burst.
const FEED_SLICE: usize = 16 * 1024;

/// Why a read was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The connection is not open under the device that asked. A connection of
    /// another device and one that does not exist look the same.
    NotThisDevice,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::NotThisDevice => write!(f, "the connection does not belong to this device"),
        }
    }
}

impl std::error::Error for ReadError {}

/// One open connection of a device, as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionInfo {
    pub id: String,
    pub rows: u16,
    pub cols: u16,
}

/// The screen at one moment. `lagged_chunks` is how many received chunks the
/// model never saw, so a screen that looks broken after a flood can be told from
/// one that is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenRead {
    pub snapshot: ScreenSnapshot,
    pub lagged_chunks: u64,
}

/// One line of the log. `seq` counts finished lines from the start of the
/// connection, so a reader can ask for the lines after the one it saw last.
/// An unfinished line (a prompt) has `complete == false` and takes the number
/// the next finished line will have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelLine {
    pub seq: u64,
    pub text: String,
    pub ts: OffsetDateTime,
    /// Offset of the line's first byte in the raw record (`conn-<id>.jsonl`).
    pub offset: u64,
    pub complete: bool,
}

/// Lines read from the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineRead {
    pub lines: Vec<ModelLine>,
    /// True when the request reaches back past what memory still holds. The
    /// older lines are in the session record; this read does not go there.
    pub out_of_range: bool,
    /// Finished lines pushed out of memory so far.
    pub dropped_lines: u64,
    pub lagged_chunks: u64,
}

struct Inner {
    log: LineLog,
    screen: Box<dyn Emulator>,
    /// Turns received bytes into what the screen model reads (GBK to UTF-8).
    filter: DisplayFilter,
    rows: u16,
    cols: u16,
    lagged_chunks: u64,
}

/// The model of one connection.
pub struct TermModel {
    device: String,
    id: String,
    inner: Mutex<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TermModel {
    pub fn new(device: &str, id: &str) -> Arc<Self> {
        // The default size is never zero, so the emulator always builds. The
        // fallback keeps this function free of a panic path.
        let screen = new_emulator(DEFAULT_ROWS, DEFAULT_COLS, 0)
            .or_else(|_| new_emulator(1, 1, 0))
            .ok();
        let screen = screen.unwrap_or_else(null_emulator);
        Arc::new(Self {
            device: device.to_owned(),
            id: id.to_owned(),
            inner: Mutex::new(Inner {
                log: LineLog::new(Charset::Utf8),
                screen,
                filter: DisplayFilter::new(View::Text(Charset::Utf8)),
                rows: DEFAULT_ROWS,
                cols: DEFAULT_COLS,
                lagged_chunks: 0,
            }),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Feed received bytes. Long input goes in slices so a reader is never kept
    /// waiting for a whole burst.
    pub fn feed(&self, ts: OffsetDateTime, bytes: &[u8]) {
        for slice in bytes.chunks(FEED_SLICE) {
            let mut inner = lock(&self.inner);
            inner.log.feed(ts, slice);
            let shown = inner.filter.apply(slice);
            inner.screen.process(&shown);
        }
    }

    /// Count chunks the subscriber lost because it fell behind.
    pub fn add_lagged(&self, chunks: u64) {
        let mut inner = lock(&self.inner);
        inner.lagged_chunks = inner.lagged_chunks.saturating_add(chunks);
    }

    /// Follow the on-screen terminal. A zero size is refused and changes nothing.
    pub fn resize(&self, rows: u16, cols: u16) -> Result<(), SizeError> {
        let mut inner = lock(&self.inner);
        inner.screen.resize(rows, cols)?;
        inner.rows = rows;
        inner.cols = cols;
        Ok(())
    }

    /// Follow the view the window shows. Hex is a display only, so the lines
    /// keep the text charset the window had before it.
    pub fn set_view(&self, view: View) {
        let View::Text(charset) = view else {
            return;
        };
        let mut inner = lock(&self.inner);
        // The same view again must not reset the decoder: that would drop a
        // character that is half received.
        if inner.filter.view() == view {
            return;
        }
        inner.log.set_charset(charset);
        inner.filter.set_view(view);
    }

    fn belongs_to(&self, device: &str) -> bool {
        self.device == device
    }

    fn size(&self) -> (u16, u16) {
        let inner = lock(&self.inner);
        (inner.rows, inner.cols)
    }

    /// The text of the screen, for a check that only reads it.
    pub(crate) fn screen_text(&self) -> String {
        self.read_screen().snapshot.text()
    }

    fn read_screen(&self) -> ScreenRead {
        let inner = lock(&self.inner);
        ScreenRead {
            snapshot: inner.screen.snapshot(),
            lagged_chunks: inner.lagged_chunks,
        }
    }

    /// Copy the lines `keep` accepts, then the unfinished one if it is
    /// accepted too. Nothing is formatted and no I/O happens under the lock.
    fn read_lines(&self, wanted: Wanted) -> LineRead {
        let inner = lock(&self.inner);
        let dropped = inner.log.dropped_lines();
        let kept = inner.log.lines();
        let mut lines: Vec<ModelLine> = Vec::new();
        let (skip, since) = match wanted {
            Wanted::Newest(n) => (kept.len().saturating_sub(n), None),
            Wanted::Since(ts) => (0, Some(ts)),
        };
        for (i, line) in kept.iter().enumerate().skip(skip) {
            if since.is_none_or(|ts| line.ts >= ts) {
                lines.push(finished(dropped + i as u64, line));
            }
        }
        if let Some(p) = inner.log.pending() {
            if since.is_none_or(|ts| p.ts >= ts) {
                let seq = dropped + kept.len() as u64;
                lines.push(ModelLine {
                    complete: false,
                    ..finished(seq, &p)
                });
            }
        }
        let out_of_range = dropped > 0
            && match wanted {
                Wanted::Newest(n) => n > kept.len(),
                Wanted::Since(ts) => kept.front().is_none_or(|l| l.ts >= ts),
            };
        LineRead {
            lines,
            out_of_range,
            dropped_lines: dropped,
            lagged_chunks: inner.lagged_chunks,
        }
    }
}

enum Wanted {
    Newest(usize),
    Since(OffsetDateTime),
}

fn finished(seq: u64, line: &serux_term::line_log::Line) -> ModelLine {
    ModelLine {
        seq,
        text: line.text.clone(),
        ts: line.ts,
        offset: line.offset,
        complete: true,
    }
}

/// An emulator that shows nothing, for the case that no size can be built.
fn null_emulator() -> Box<dyn Emulator> {
    struct Null;
    impl Emulator for Null {
        fn process(&mut self, _: &[u8]) {}
        fn snapshot(&self) -> ScreenSnapshot {
            ScreenSnapshot {
                lines: Vec::new(),
                cursor: (0, 0),
                alt_screen: false,
                rows: 0,
                cols: 0,
            }
        }
        fn resize(&mut self, _: u16, _: u16) -> Result<(), SizeError> {
            Ok(())
        }
    }
    Box::new(Null)
}

/// All models of the running app, keyed by connection id. Connection ids are
/// unique across devices (F-SER-10), so one map is enough.
#[derive(Default)]
pub struct TermModels {
    map: Mutex<HashMap<String, Arc<TermModel>>>,
}

impl TermModels {
    pub fn insert(&self, model: Arc<TermModel>) {
        lock(&self.map).insert(model.id.clone(), model);
    }

    pub fn remove(&self, id: &str) {
        lock(&self.map).remove(id);
    }

    /// The open connections of `device`, ordered by id.
    pub fn list(&self, device: &str) -> Vec<ConnectionInfo> {
        // Only the `Arc`s are copied under the registry lock.
        let mut own: Vec<Arc<TermModel>> = lock(&self.map)
            .values()
            .filter(|m| m.belongs_to(device))
            .cloned()
            .collect();
        own.sort_by(|a, b| a.id.cmp(&b.id));
        own.iter()
            .map(|m| {
                let (rows, cols) = m.size();
                ConnectionInfo {
                    id: m.id.clone(),
                    rows,
                    cols,
                }
            })
            .collect()
    }

    /// The device of an open connection. `None` for an unknown connection and
    /// for a local shell, which has no model.
    pub fn device_of(&self, id: &str) -> Option<String> {
        lock(&self.map).get(id).map(|m| m.device.clone())
    }

    /// The screen of one connection of `device`.
    pub fn screen(&self, device: &str, id: &str) -> Result<ScreenRead, ReadError> {
        Ok(self.get(device, id)?.read_screen())
    }

    /// The newest `n` finished lines of one connection of `device`, oldest
    /// first, and the unfinished last line after them if there is one.
    pub fn recent_lines(&self, device: &str, id: &str, n: usize) -> Result<LineRead, ReadError> {
        Ok(self.get(device, id)?.read_lines(Wanted::Newest(n)))
    }

    /// The lines whose time is `since` or later, oldest first.
    pub fn lines_since(
        &self,
        device: &str,
        id: &str,
        since: OffsetDateTime,
    ) -> Result<LineRead, ReadError> {
        Ok(self.get(device, id)?.read_lines(Wanted::Since(since)))
    }

    /// The model of `id`, only when it belongs to `device`.
    pub fn get(&self, device: &str, id: &str) -> Result<Arc<TermModel>, ReadError> {
        lock(&self.map)
            .get(id)
            .filter(|m| m.belongs_to(device))
            .cloned()
            .ok_or(ReadError::NotThisDevice)
    }
}

/// Feed `model` from `link` until `stop` is set or the link ends. The last
/// bytes are fed before returning.
pub async fn run(link: Arc<dyn ByteLink>, model: Arc<TermModel>, stop: Arc<AtomicBool>) {
    let mut batcher = Batcher::new(link.subscribe());
    loop {
        // A timeout only wakes the loop to look at `stop`; `ready` is cancel
        // safe, so a chunk it already took is not lost.
        let _ = tokio::time::timeout(STOP_CHECK, batcher.ready()).await;
        let batch = batcher.take(TAKE_BYTES);
        if batch.lagged_chunks > 0 {
            model.add_lagged(batch.lagged_chunks);
        }
        let more = batch.bytes.len() >= TAKE_BYTES;
        if !batch.bytes.is_empty() {
            let ts = batch.first_ts.unwrap_or_else(OffsetDateTime::now_utc);
            model.feed(ts, &batch.bytes);
        }
        let over =
            batch.closed || link.state() == LinkState::Closed || stop.load(Ordering::Relaxed);
        // What is still queued is taken first, so closing loses nothing.
        if over && !more {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_term::line_log::SCROLLBACK_LINES;
    use serux_transport::link::RX_CHANNEL_CAPACITY;
    use serux_transport::mem_link::ConsoleMode;
    use serux_transport::MemLink;
    use time::macros::datetime;

    const DEV: &str = "thor-a";
    const CONN: &str = "com:com5";

    fn t0() -> OffsetDateTime {
        datetime!(2026-11-23 10:00:00 UTC)
    }

    fn at(sec: i64) -> OffsetDateTime {
        t0() + time::Duration::seconds(sec)
    }

    fn registry() -> (TermModels, Arc<TermModel>) {
        let models = TermModels::default();
        let model = TermModel::new(DEV, CONN);
        models.insert(Arc::clone(&model));
        (models, model)
    }

    fn fixture(name: &str) -> Vec<u8> {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/transcripts");
        std::fs::read(dir.join(name)).unwrap()
    }

    fn texts(read: &LineRead) -> Vec<&str> {
        read.lines.iter().map(|l| l.text.as_str()).collect()
    }

    /// Wait up to two seconds for `ready` to hold.
    async fn eventually(mut ready: impl FnMut() -> bool) {
        for _ in 0..200 {
            if ready() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(ready(), "condition not reached in time");
    }

    fn started(link: &Arc<MemLink>, model: &Arc<TermModel>) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let as_link: Arc<dyn ByteLink> = link.clone();
        tokio::spawn(run(as_link, Arc::clone(model), Arc::clone(&stop)));
        stop
    }

    #[tokio::test]
    async fn bytes_pushed_to_a_link_reach_the_screen_and_the_lines() {
        let (models, model) = registry();
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = started(&link, &model);
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.push_rx(b"login: admin\r\nPassword: ");
        eventually(|| {
            models
                .recent_lines(DEV, CONN, 5)
                .is_ok_and(|r| r.lines.len() == 2)
        })
        .await;
        stop.store(true, Ordering::Relaxed);

        let screen = models.screen(DEV, CONN).unwrap().snapshot;
        assert_eq!(screen.lines[0], "login: admin");
        assert_eq!(screen.lines[1], "Password:");
        let read = models.recent_lines(DEV, CONN, 5).unwrap();
        assert_eq!(texts(&read), ["login: admin", "Password: "]);
        assert!(read.lines[0].complete && !read.lines[1].complete);
        assert_eq!((read.lines[0].seq, read.lines[1].seq), (0, 1));
        assert!(!read.out_of_range);
    }

    #[tokio::test]
    async fn pushing_faster_than_the_model_reads_never_blocks_the_link() {
        let (models, model) = registry();
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = started(&link, &model);
        tokio::time::sleep(Duration::from_millis(60)).await;

        // The test thread is the only thread of this runtime, so the model task
        // cannot run while this loop does: the model is as slow as it can be.
        let began = std::time::Instant::now();
        let chunks = RX_CHANNEL_CAPACITY * 3;
        for i in 0..chunks {
            link.push_rx(format!("row {i}\r\n").as_bytes());
        }
        let took = began.elapsed();

        assert!(took < Duration::from_secs(2), "push took {took:?}");
        eventually(|| models.screen(DEV, CONN).is_ok_and(|s| s.lagged_chunks > 0)).await;
        stop.store(true, Ordering::Relaxed);
        let lagged = models.screen(DEV, CONN).unwrap().lagged_chunks;
        // Dropped chunks are counted, and every chunk was either seen or counted.
        let read = models.recent_lines(DEV, CONN, usize::MAX).unwrap();
        assert_eq!(read.lagged_chunks, lagged);
        assert_eq!(read.lines.len() as u64 + lagged, chunks as u64);
    }

    #[test]
    fn memory_keeps_the_newest_scrollback_lines_and_says_when_a_read_reaches_further() {
        let (models, model) = registry();
        let total = SCROLLBACK_LINES + 500;
        for i in 0..total {
            model.feed(
                at(i64::try_from(i).unwrap()),
                format!("line {i}\r\n").as_bytes(),
            );
        }

        let read = models.recent_lines(DEV, CONN, total).unwrap();
        assert_eq!(read.lines.len(), SCROLLBACK_LINES);
        assert_eq!(read.dropped_lines, 500);
        assert!(read.out_of_range, "asked for more than memory holds");
        assert_eq!(read.lines[0].text, "line 500");
        assert_eq!(read.lines[0].seq, 500);

        let small = models.recent_lines(DEV, CONN, 3).unwrap();
        assert_eq!(texts(&small), ["line 10497", "line 10498", "line 10499"]);
        assert!(!small.out_of_range);
    }

    #[test]
    fn a_time_before_the_oldest_kept_line_is_out_of_range_only_when_lines_were_lost() {
        let (models, model) = registry();
        for i in 0..SCROLLBACK_LINES + 10 {
            model.feed(at(100 + i64::try_from(i).unwrap()), b"x\r\n");
        }
        let early = models.lines_since(DEV, CONN, at(0)).unwrap();
        assert!(early.out_of_range);
        assert_eq!(early.lines.len(), SCROLLBACK_LINES);

        let (models, model) = registry();
        model.feed(at(100), b"a\r\n");
        let all = models.lines_since(DEV, CONN, at(0)).unwrap();
        assert!(!all.out_of_range, "nothing was dropped, nothing is missing");
        assert_eq!(texts(&all), ["a"]);
    }

    #[test]
    fn lines_since_returns_the_lines_from_that_time_on() {
        let (models, model) = registry();
        model.feed(at(1), b"one\r\n");
        model.feed(at(5), b"two\r\n");
        model.feed(at(9), b"three\r\nprom");

        let read = models.lines_since(DEV, CONN, at(5)).unwrap();

        assert_eq!(texts(&read), ["two", "three", "prom"]);
        assert!(!read.lines[2].complete);
    }

    #[test]
    fn a_connection_of_another_device_is_refused_like_one_that_does_not_exist() {
        let (models, model) = registry();
        model.feed(at(1), b"secret-ish output\r\n");

        let other = models.recent_lines("other-device", CONN, 5);
        let missing = models.recent_lines(DEV, "com:nope", 5);

        assert_eq!(other, Err(ReadError::NotThisDevice));
        assert_eq!(missing, Err(ReadError::NotThisDevice));
        assert_eq!(
            models.screen("other-device", CONN),
            Err(ReadError::NotThisDevice)
        );
        assert_eq!(
            models.lines_since("other-device", CONN, at(0)),
            Err(ReadError::NotThisDevice)
        );
        assert!(models.list("other-device").is_empty());
        assert_eq!(models.list(DEV).len(), 1);
        assert_eq!(
            ReadError::NotThisDevice.to_string(),
            "the connection does not belong to this device"
        );
    }

    #[test]
    fn the_list_shows_only_the_connections_of_the_asking_device_in_id_order() {
        let models = TermModels::default();
        models.insert(TermModel::new(DEV, "ssh:b"));
        models.insert(TermModel::new(DEV, "com:a"));
        models.insert(TermModel::new("other", "com:z"));

        let ids: Vec<String> = models.list(DEV).into_iter().map(|c| c.id).collect();

        assert_eq!(ids, ["com:a", "ssh:b"]);
    }

    #[test]
    fn a_removed_connection_can_no_longer_be_read() {
        let (models, _model) = registry();
        models.remove(CONN);

        assert_eq!(models.screen(DEV, CONN), Err(ReadError::NotThisDevice));
    }

    #[test]
    fn the_screen_follows_the_size_of_the_window() {
        let (models, model) = registry();
        model.feed(at(1), b"keep me\r\n");

        model.resize(30, 100).unwrap();

        let snap = models.screen(DEV, CONN).unwrap().snapshot;
        assert_eq!((snap.rows, snap.cols), (30, 100));
        assert_eq!(snap.lines[0], "keep me");
        let info = &models.list(DEV)[0];
        assert_eq!((info.rows, info.cols), (30, 100));
    }

    #[test]
    fn a_zero_size_is_refused_and_the_size_stays() {
        let (models, model) = registry();

        assert_eq!(model.resize(0, 80), Err(SizeError::Zero));
        assert_eq!(model.resize(24, 0), Err(SizeError::Zero));

        let snap = models.screen(DEV, CONN).unwrap().snapshot;
        assert_eq!((snap.rows, snap.cols), (DEFAULT_ROWS, DEFAULT_COLS));
    }

    #[test]
    fn after_a_view_switch_new_bytes_are_decoded_with_the_new_charset() {
        let (models, model) = registry();
        model.feed(at(1), "好\r\n".as_bytes());

        model.set_view(View::Text(Charset::Gbk));
        model.feed(at(2), &[0xD6, 0xD0, b'\r', b'\n']);

        let read = models.recent_lines(DEV, CONN, 5).unwrap();
        assert_eq!(texts(&read), ["好", "中"]);
        let screen = models.screen(DEV, CONN).unwrap().snapshot;
        assert_eq!(&screen.lines[..2], ["好", "中"]);

        model.set_view(View::Text(Charset::Utf8));
        model.feed(at(3), "好\r\n".as_bytes());
        let read = models.recent_lines(DEV, CONN, 1).unwrap();
        assert_eq!(texts(&read), ["好"]);
    }

    #[test]
    fn the_hex_view_changes_what_is_shown_but_not_what_the_model_reads() {
        let (models, model) = registry();
        model.set_view(View::Text(Charset::Gbk));

        model.set_view(View::Hex);
        model.feed(at(1), &[0xD6, 0xD0, b'\r', b'\n']);

        let read = models.recent_lines(DEV, CONN, 5).unwrap();
        assert_eq!(texts(&read), ["中"], "still the charset before hex");
    }

    #[test]
    fn a_split_gbk_character_is_read_whole() {
        let (models, model) = registry();
        model.set_view(View::Text(Charset::Gbk));

        model.feed(at(1), &[0xD6]);
        model.feed(at(1), &[0xD0, b'\r', b'\n']);

        let screen = models.screen(DEV, CONN).unwrap().snapshot;
        assert_eq!(screen.lines[0], "中");
    }

    #[test]
    fn the_screen_after_vim_equals_the_screen_of_a_bare_emulator() {
        let raw = fixture("vim_open_exit.bin");
        let (models, model) = registry();
        for piece in raw.chunks(61) {
            model.feed(t0(), piece);
        }
        let mut bare = new_emulator(DEFAULT_ROWS, DEFAULT_COLS, 0).unwrap();
        bare.process(&raw);

        let snap = models.screen(DEV, CONN).unwrap().snapshot;

        assert_eq!(snap, bare.snapshot());
        assert!(!snap.alt_screen, "vim exited");
    }

    #[test]
    fn htop_on_the_alternate_screen_is_readable_from_the_model() {
        let raw = fixture("htop_one_screen.bin");
        let leave = b"\x1b[?1049l";
        let at_leave = raw.windows(leave.len()).rposition(|w| w == leave).unwrap();
        // htop clears its last row just before it leaves; stop before that.
        let cleanup = b"\x1b[24d\x1b[J";
        let shown = &raw[..at_leave];
        let at_cleanup = shown
            .windows(cleanup.len())
            .rposition(|w| w == cleanup)
            .unwrap();
        let (models, model) = registry();
        model.feed(t0(), &shown[..at_cleanup]);

        let snap = models.screen(DEV, CONN).unwrap().snapshot;

        assert!(snap.alt_screen);
        assert!(snap.lines[4].contains("Mem["));
        assert!(snap.lines[23].contains("F10"));
    }

    #[test]
    fn the_line_log_of_a_full_screen_program_is_noise_that_stays_bounded() {
        // Known limit: the line log reads a byte stream, not a screen. Cursor
        // moves are dropped, so a redrawing program leaves text fragments in it.
        let raw = fixture("htop_one_screen.bin");
        let (models, model) = registry();
        for _ in 0..400 {
            model.feed(t0(), &raw);
        }

        let read = models.recent_lines(DEV, CONN, usize::MAX).unwrap();

        assert!(read.lines.len() <= SCROLLBACK_LINES);
        assert!(models.screen(DEV, CONN).is_ok());
    }

    #[tokio::test]
    async fn the_task_ends_when_the_link_is_gone() {
        let (_models, model) = registry();
        let link = MemLink::new(ConsoleMode::Silent);
        let as_link: Arc<dyn ByteLink> = link.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(run(as_link, model, stop));
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.disconnect();

        let done = tokio::time::timeout(Duration::from_secs(2), task).await;
        assert!(done.is_ok(), "the task must end with the link");
    }

    #[tokio::test]
    async fn the_task_ends_when_stop_is_set_on_a_silent_link() {
        let (_models, model) = registry();
        let link = MemLink::new(ConsoleMode::Silent);
        let as_link: Arc<dyn ByteLink> = link.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn(run(as_link, model, Arc::clone(&stop)));
        tokio::time::sleep(Duration::from_millis(60)).await;

        stop.store(true, Ordering::Relaxed);

        let done = tokio::time::timeout(STOP_CHECK * 10, task).await;
        assert!(done.is_ok(), "stop must end the task without any byte");
    }

    #[test]
    fn device_of_names_the_device_of_an_open_connection_only() {
        let (models, _model) = registry();
        models.insert(TermModel::new("thor-b", "ssh:10-0-0-2"));

        assert_eq!(models.device_of(CONN).as_deref(), Some(DEV));
        assert_eq!(models.device_of("ssh:10-0-0-2").as_deref(), Some("thor-b"));
        assert_eq!(models.device_of("com:unknown"), None);
        // A local shell has no model, so it has no device.
        assert_eq!(models.device_of("local:1"), None);
        models.remove(CONN);
        assert_eq!(models.device_of(CONN), None);
    }
}
