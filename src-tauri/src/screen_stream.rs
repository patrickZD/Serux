//! The screen stream of one connection: link bytes to the window, and back to
//! a new window after a reload (T35e, DESIGN.md 4.14.3).
//!
//! The stream owns the connection's receiver for the connection's whole life, so
//! it keeps reading when the window goes away. Bytes that cannot be sent wait in
//! the backlog ring; `reattach` gives the ring to a new window and goes live
//! again. One window at a time: attaching a new one drops the old.
//!
//! `Sink` is the way to a window. In the app it is a Tauri channel; in tests it
//! is a recording fake, so the whole sequence runs without a window.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serux_transport::Batch;
use time::OffsetDateTime;

use crate::backlog::{Backlog, Ring};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Why a window could not be brought up to date or sent to: it is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowGone;

impl std::fmt::Display for WindowGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the window went away")
    }
}

impl std::error::Error for WindowGone {}

/// One way to a window. `send` fails when the window is gone.
pub trait Sink: Send + Sync {
    fn send(&self, ts: OffsetDateTime, display_bytes: &[u8]) -> Result<(), WindowGone>;
}

/// A window that is being brought up to date. What arrives meanwhile waits in
/// `queued` and is sent after the history, so nothing is lost or put out of order
/// and the link never has to wait for the replay (RL-05).
struct Joining {
    /// Which `reattach` call owns this state. A later call replaces the state, and the earlier
    /// one must then neither finish it nor clear it.
    owner: u64,
    queued: Vec<(OffsetDateTime, Vec<u8>)>,
}

enum Target {
    /// No window: bytes only go to the ring.
    None,
    /// A window that is up to date.
    Live(Arc<dyn Sink>),
    /// A window being caught up. See `Joining`.
    Joining(Joining),
}

/// What happens to received bytes after they are read from the link.
pub struct Screen {
    target: Mutex<Target>,
    ring: Mutex<Ring>,
    stopped: AtomicBool,
    /// The number of the last `reattach` call.
    attaches: AtomicU64,
}

impl Screen {
    pub fn new(first: Arc<dyn Sink>, ring: Ring) -> Self {
        Self {
            target: Mutex::new(Target::Live(first)),
            ring: Mutex::new(ring),
            stopped: AtomicBool::new(false),
            attaches: AtomicU64::new(0),
        }
    }

    /// Take received bytes. They always go into the ring, so a window that
    /// attaches later is shown them. To a live window they are sent at once, and
    /// a failed send detaches it. To a window still catching up they are queued
    /// behind the history. Never waits for a window.
    pub fn deliver(&self, raw: &Batch, shown: &[u8]) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let Some(ts) = raw.first_ts else {
            return;
        };
        lock(&self.ring).push(ts, &raw.bytes, shown);
        if shown.is_empty() {
            return;
        }
        let live = {
            let mut target = lock(&self.target);
            match &mut *target {
                Target::Joining(j) => {
                    j.queued.push((ts, shown.to_vec()));
                    return;
                }
                Target::Live(sink) => Some(Arc::clone(sink)),
                Target::None => None,
            }
        };
        if let Some(sink) = live {
            // Sent outside the lock: a slow window must not hold up the link.
            if sink.send(ts, shown).is_err() {
                let mut target = lock(&self.target);
                // Only detach this window; a newer one may have been put in.
                if matches!(&*target, Target::Live(s) if Arc::ptr_eq(s, &sink)) {
                    *target = Target::None;
                }
            }
        }
    }

    /// Bring `sink` up to date and make it the current window. The old window, if
    /// any, is dropped at once. `render` turns raw bytes into what the new
    /// window's view shows.
    ///
    /// The ring is held only long enough to copy it. The history is then sent
    /// without any lock, while bytes that keep arriving queue up and follow it.
    /// If the new window fails at any point, no window is attached.
    pub fn reattach(
        &self,
        sink: Arc<dyn Sink>,
        render: &dyn Fn(&[u8]) -> Vec<u8>,
    ) -> Result<Backlog, WindowGone> {
        // The snapshot and the switch to `Joining` happen under one lock, so a
        // byte is either in the snapshot or in the queue, never in both or
        // neither.
        let owner = self.attaches.fetch_add(1, Ordering::SeqCst) + 1;
        let backlog = {
            let mut target = lock(&self.target);
            let backlog = lock(&self.ring).snapshot();
            *target = Target::Joining(Joining {
                owner,
                queued: Vec::new(),
            });
            backlog
        };
        for piece in &backlog.pieces {
            // Prefer the stored display bytes (fold-applied). Fall back to
            // render(raw) only when eviction truncated the display bytes.
            let shown = if !piece.display.is_empty() {
                piece.display.clone()
            } else {
                render(&piece.bytes)
            };
            if !shown.is_empty() && sink.send(piece.ts, &shown).is_err() {
                self.give_up(owner);
                return Err(WindowGone);
            }
        }
        // Drain what queued up, then go live. Delivering stays possible all the
        // while; the loop ends once nothing new arrived since the last look.
        loop {
            let batch = {
                let mut target = lock(&self.target);
                let Target::Joining(j) = &mut *target else {
                    // A stop took over while we replayed.
                    return Err(WindowGone);
                };
                if j.owner != owner {
                    // A later reattach took over: it is the window now.
                    return Err(WindowGone);
                }
                if j.queued.is_empty() {
                    *target = Target::Live(Arc::clone(&sink));
                    break;
                }
                std::mem::take(&mut j.queued)
            };
            for (ts, bytes) in batch {
                if sink.send(ts, &bytes).is_err() {
                    self.give_up(owner);
                    return Err(WindowGone);
                }
            }
        }
        Ok(backlog)
    }

    /// A replay failed: no window is attached, unless a later one has taken over meanwhile.
    fn give_up(&self, owner: u64) {
        let mut target = lock(&self.target);
        if matches!(&*target, Target::Joining(j) if j.owner == owner) {
            *target = Target::None;
        }
    }

    /// True when no window is attached right now.
    pub fn is_detached(&self) -> bool {
        matches!(&*lock(&self.target), Target::None)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        *lock(&self.target) = Target::None;
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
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

    fn batch(second: u8, bytes: &[u8]) -> Batch {
        Batch {
            bytes: bytes.to_vec(),
            first_ts: Some(at(second)),
            lagged_chunks: 0,
            closed: false,
        }
    }

    /// Records what a window would receive, and can be made to fail like a
    /// reloaded one.
    #[derive(Default)]
    struct Window {
        got: Mutex<Vec<(OffsetDateTime, Vec<u8>)>>,
        gone: AtomicBool,
    }

    impl Window {
        fn text(&self) -> String {
            let got = lock(&self.got);
            String::from_utf8(got.iter().flat_map(|(_, b)| b.clone()).collect()).unwrap()
        }
        fn go(&self) {
            self.gone.store(true, Ordering::SeqCst);
        }
    }

    impl Sink for Window {
        fn send(&self, ts: OffsetDateTime, bytes: &[u8]) -> Result<(), WindowGone> {
            if self.gone.load(Ordering::SeqCst) {
                return Err(WindowGone);
            }
            lock(&self.got).push((ts, bytes.to_vec()));
            Ok(())
        }
    }

    fn keep(bytes: &[u8]) -> Vec<u8> {
        bytes.to_vec()
    }

    fn screen(w: &Arc<Window>) -> Screen {
        Screen::new(w.clone() as Arc<dyn Sink>, Ring::new(1024))
    }

    #[test]
    fn a_live_window_receives_what_arrives() {
        let w = Arc::new(Window::default());
        let s = screen(&w);

        s.deliver(&batch(1, b"hello "), b"hello ");
        s.deliver(&batch(2, b"world"), b"world");

        assert_eq!(w.text(), "hello world");
    }

    #[test]
    fn a_window_that_goes_away_is_detached_and_the_stream_keeps_reading() {
        let w = Arc::new(Window::default());
        let s = screen(&w);
        s.deliver(&batch(1, b"before"), b"before");

        w.go();
        s.deliver(&batch(2, b"during"), b"during");

        assert!(s.is_detached());
        // The stream did not stop: more bytes are still accepted and kept.
        s.deliver(&batch(3, b" more"), b" more");
    }

    #[test]
    fn a_new_window_is_shown_everything_it_missed_then_goes_live() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        s.deliver(&batch(1, b"one "), b"one ");
        old.go();
        s.deliver(&batch(2, b"two "), b"two ");

        let fresh = Arc::new(Window::default());
        let backlog = s.reattach(fresh.clone() as Arc<dyn Sink>, &keep).unwrap();
        s.deliver(&batch(3, b"three"), b"three");

        assert_eq!(fresh.text(), "one two three");
        assert!(!backlog.truncated);
        assert!(!s.is_detached());
    }

    #[test]
    fn the_new_window_gets_each_piece_with_its_own_arrival_time() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        s.deliver(&batch(1, b"a"), b"a");
        s.deliver(&batch(5, b"b"), b"b");

        let fresh = Arc::new(Window::default());
        s.reattach(fresh.clone() as Arc<dyn Sink>, &keep).unwrap();

        let times: Vec<_> = lock(&fresh.got).iter().map(|(t, _)| *t).collect();
        assert_eq!(
            times,
            [at(1), at(5)],
            "the time is when it came, not when it was shown again"
        );
    }

    #[test]
    fn the_old_window_gets_nothing_after_a_new_one_attaches() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        let fresh = Arc::new(Window::default());
        s.reattach(fresh.clone() as Arc<dyn Sink>, &keep).unwrap();

        s.deliver(&batch(1, b"after"), b"after");

        assert_eq!(old.text(), "");
        assert_eq!(fresh.text(), "after");
    }

    #[test]
    fn what_is_replayed_uses_the_stored_display_bytes_not_the_render_function() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        s.deliver(&batch(1, b"AB"), b"AB");
        old.go();

        let fresh = Arc::new(Window::default());
        let hex = |b: &[u8]| {
            b.iter()
                .map(|x| format!("{x:02X} "))
                .collect::<String>()
                .into_bytes()
        };
        s.reattach(fresh.clone() as Arc<dyn Sink>, &hex).unwrap();

        // The stored display bytes ("AB") are used, not the hex render.
        // This preserves fold output that cannot be reconstructed.
        assert_eq!(fresh.text(), "AB");
    }

    #[test]
    fn a_window_that_is_gone_again_during_the_replay_is_not_made_current() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        s.deliver(&batch(1, b"x"), b"x");
        old.go();
        let dead = Arc::new(Window::default());
        dead.go();

        let result = s.reattach(dead.clone() as Arc<dyn Sink>, &keep);

        assert!(result.is_err());
        assert!(s.is_detached(), "a dead window must not stay attached");
    }

    #[test]
    fn a_second_reload_is_shown_the_same_history_again() {
        let first = Arc::new(Window::default());
        let s = screen(&first);
        s.deliver(&batch(1, b"history"), b"history");
        first.go();

        let second = Arc::new(Window::default());
        s.reattach(second.clone() as Arc<dyn Sink>, &keep).unwrap();
        second.go();
        let third = Arc::new(Window::default());
        s.reattach(third.clone() as Arc<dyn Sink>, &keep).unwrap();

        assert_eq!(third.text(), "history");
    }

    #[test]
    fn a_full_ring_tells_the_new_window_that_older_output_is_gone() {
        let w = Arc::new(Window::default());
        let s = Screen::new(w.clone() as Arc<dyn Sink>, Ring::new(4));
        s.deliver(&batch(1, b"abcdef"), b"abcdef");
        w.go();

        let fresh = Arc::new(Window::default());
        let backlog = s.reattach(fresh.clone() as Arc<dyn Sink>, &keep).unwrap();

        assert!(backlog.truncated);
        assert_eq!(fresh.text(), "cdef");
    }

    #[test]
    fn the_link_is_never_held_up_by_a_replay_in_progress() {
        // RL-05: a slow window must not slow the link. While the history is
        // being sent, the read loop must still be able to deliver.
        let old = Arc::new(Window::default());
        let s = Arc::new(screen(&old));
        // Push raw-only (empty display) so reattach calls the render function,
        // which is where the concurrency probe runs.
        lock(&s.ring).push(batch(1, b"A").first_ts.unwrap(), b"A", b"");
        old.go();
        let fresh = Arc::new(Window::default());
        let link = Arc::clone(&s);
        let delivered_during = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&delivered_during);
        let render: &dyn Fn(&[u8]) -> Vec<u8> = &|b| {
            // The link delivers while this piece is being rendered and sent. If
            // the replay held the ring, this thread would never finish.
            let l = Arc::clone(&link);
            let done = std::thread::spawn(move || l.deliver(&batch(2, b"B"), b"B"));
            let started = std::time::Instant::now();
            while !done.is_finished() {
                if started.elapsed() > std::time::Duration::from_secs(2) {
                    return b.to_vec(); // blocked: leave the flag false and fail below
                }
                std::thread::yield_now();
            }
            flag.store(true, Ordering::SeqCst);
            done.join().unwrap();
            b.to_vec()
        };

        s.reattach(fresh.clone() as Arc<dyn Sink>, render).unwrap();

        assert!(
            delivered_during.load(Ordering::SeqCst),
            "the read loop was blocked by the replay"
        );
    }

    #[test]
    fn a_byte_that_arrives_during_the_replay_reaches_the_new_window_once_and_in_order() {
        let old = Arc::new(Window::default());
        let s = Arc::new(screen(&old));
        // Push raw-only so reattach calls the render function.
        lock(&s.ring).push(batch(1, b"A").first_ts.unwrap(), b"A", b"");
        old.go();
        let fresh = Arc::new(Window::default());
        let link = Arc::clone(&s);
        let render: &dyn Fn(&[u8]) -> Vec<u8> = &|b| {
            let l = Arc::clone(&link);
            std::thread::spawn(move || l.deliver(&batch(2, b"B"), b"B"))
                .join()
                .unwrap();
            b.to_vec()
        };

        s.reattach(fresh.clone() as Arc<dyn Sink>, render).unwrap();
        s.deliver(&batch(3, b"C"), b"C");

        assert_eq!(fresh.text(), "ABC", "each once, oldest first, none lost");
    }

    #[test]
    fn a_failed_reattach_leaves_no_window_attached_not_the_stale_one() {
        let old = Arc::new(Window::default());
        let s = screen(&old);
        s.deliver(&batch(1, b"x"), b"x");
        // The old window is still alive here. A reattach that fails must not
        // leave things as they were by accident.
        let dead = Arc::new(Window::default());
        dead.go();

        assert!(s.reattach(dead.clone() as Arc<dyn Sink>, &keep).is_err());
        s.deliver(&batch(2, b"y"), b"y");

        assert_eq!(
            old.text(),
            "x",
            "the replaced window is dropped even if the new one failed"
        );
    }

    /// Fails a send only after a newer window has taken over, like an old
    /// reloaded window whose send was already in flight.
    struct SlowFail {
        screen: Mutex<Option<Arc<Screen>>>,
        fresh: Arc<Window>,
    }

    impl Sink for SlowFail {
        fn send(&self, _ts: OffsetDateTime, _bytes: &[u8]) -> Result<(), WindowGone> {
            // While this send is in flight, the person reloads and a new window
            // attaches. Then this send fails, because its window is gone.
            let screen = lock(&self.screen).clone().expect("wired");
            screen
                .reattach(self.fresh.clone() as Arc<dyn Sink>, &keep)
                .unwrap();
            Err(WindowGone)
        }
    }

    #[test]
    fn a_late_failure_of_the_old_window_does_not_detach_the_new_one() {
        let fresh = Arc::new(Window::default());
        let old = Arc::new(SlowFail {
            screen: Mutex::new(None),
            fresh: Arc::clone(&fresh),
        });
        let s = Arc::new(Screen::new(old.clone() as Arc<dyn Sink>, Ring::new(1024)));
        *lock(&old.screen) = Some(Arc::clone(&s));

        s.deliver(&batch(1, b"x"), b"x"); // the old sink fails after the new one attached

        assert!(
            !s.is_detached(),
            "the new window was kicked out by the old one's failure"
        );
        s.deliver(&batch(2, b"y"), b"y");
        assert!(fresh.text().ends_with('y'));
    }

    #[test]
    fn nothing_is_delivered_after_stop_even_to_the_ring() {
        let w = Arc::new(Window::default());
        let s = screen(&w);
        s.stop();

        s.deliver(&batch(1, b"late"), b"late");

        let fresh = Arc::new(Window::default());
        let _ = s.reattach(fresh.clone() as Arc<dyn Sink>, &keep);
        assert_eq!(fresh.text(), "", "a stopped stream keeps nothing new");
    }

    /// A window whose first send waits until the test lets it go, so two replays can be
    /// made to overlap in a fixed order.
    struct Gated {
        window: Window,
        reached: std::sync::mpsc::SyncSender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        first: AtomicBool,
    }

    impl Sink for Gated {
        fn send(&self, ts: OffsetDateTime, bytes: &[u8]) -> Result<(), WindowGone> {
            if !self.first.swap(true, Ordering::SeqCst) {
                let _ = self.reached.send(());
                let _ = lock(&self.release).recv();
            }
            self.window.send(ts, bytes)
        }
    }

    fn gated() -> (
        Arc<Gated>,
        std::sync::mpsc::Receiver<()>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (reached, wait_reached) = std::sync::mpsc::sync_channel(1);
        let (release, wait_release) = std::sync::mpsc::channel();
        let sink = Arc::new(Gated {
            window: Window::default(),
            reached,
            release: Mutex::new(wait_release),
            first: AtomicBool::new(false),
        });
        (sink, wait_reached, release)
    }

    // A reloading window (React StrictMode mounts twice in dev) asks twice for the
    // same connection. Each ask replays the history, and the one that comes later
    // is the window; the earlier one is dropped (DESIGN.md 4.14.3). The earlier one
    // finishing last or first must not make the later one fail.
    #[test]
    fn two_overlapping_reattaches_leave_the_later_window_live() {
        let old = Arc::new(Window::default());
        let s = Arc::new(screen(&old));
        s.deliver(&batch(1, b"history"), b"history");

        let (a, a_reached, a_release) = gated();
        let (b, b_reached, b_release) = gated();
        let first = {
            let s = Arc::clone(&s);
            let a = Arc::clone(&a);
            std::thread::spawn(move || s.reattach(a as Arc<dyn Sink>, &keep).map(|_| ()))
        };
        a_reached.recv().unwrap();
        let second = {
            let s = Arc::clone(&s);
            let b = Arc::clone(&b);
            std::thread::spawn(move || s.reattach(b as Arc<dyn Sink>, &keep).map(|_| ()))
        };
        b_reached.recv().unwrap();

        // The earlier replay ends while the later one is still being sent.
        a_release.send(()).unwrap();
        let first_result = first.join().unwrap();
        b_release.send(()).unwrap();
        let second_result = second.join().unwrap();

        assert_eq!(
            first_result,
            Err(WindowGone),
            "the earlier window was taken over"
        );
        assert_eq!(
            second_result,
            Ok(()),
            "the later window must be the live one"
        );
        s.deliver(&batch(2, b"after"), b"after");
        assert!(b.window.text().ends_with("after"));
        assert!(!a.window.text().ends_with("after"));
    }

    #[test]
    fn stopping_ends_the_stream_and_detaches_the_window() {
        let w = Arc::new(Window::default());
        let s = screen(&w);

        s.stop();
        s.deliver(&batch(1, b"late"), b"late");

        assert!(s.stopped());
        assert_eq!(w.text(), "");
    }
}
