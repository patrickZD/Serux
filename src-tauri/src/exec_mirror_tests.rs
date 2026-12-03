use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serux_types::frame::Stream;

use crate::exec_mirror::{MirrorEvent, MirrorFeed, MIRROR_LATENCY, MIRROR_PENDING_BYTES};

// DESIGN.md 3.1.20, AC-212, AC-213: the feed only forwards a display copy of the output. It
// batches by time, keeps its buffer bounded, hides the sudo prompt marker, and never fails
// the action.

type Seen = Arc<Mutex<Vec<MirrorEvent>>>;

fn feed() -> (MirrorFeed, Seen) {
    let seen: Seen = Arc::default();
    let sink = Arc::clone(&seen);
    let feed = MirrorFeed::new(Arc::new(move |event| {
        sink.lock().expect("lock").push(event);
    }));
    (feed, seen)
}

fn texts(seen: &Seen) -> Vec<String> {
    seen.lock()
        .expect("lock")
        .iter()
        .map(|e| e.text.clone())
        .collect()
}

#[test]
fn the_first_chunk_goes_out_at_once() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"hello", t0);
    assert_eq!(texts(&seen), ["hello"]);
    let event = seen.lock().expect("lock")[0].clone();
    assert_eq!(event.connection_id, "c1");
    assert_eq!(event.action_id, "a1");
    assert_eq!(event.conversation_id, "conv");
    assert_eq!(event.stream, "stdout");
}

#[test]
fn chunks_inside_the_latency_are_held_and_sent_together() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"one ", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"two ",
        t0 + Duration::from_millis(10),
    );
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"three",
        t0 + Duration::from_millis(20),
    );
    assert_eq!(texts(&seen), ["one "]);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"!",
        t0 + MIRROR_LATENCY,
    );
    assert_eq!(texts(&seen), ["one ", "two three!"]);
}

#[test]
fn finish_sends_what_is_still_held() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"one", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"tail",
        t0 + Duration::from_millis(5),
    );
    feed.finish("a1");
    assert_eq!(texts(&seen), ["one", "tail"]);
    feed.finish("a1");
    assert_eq!(texts(&seen).len(), 2, "a second finish sends nothing");
}

#[test]
fn stdout_and_stderr_are_sent_apart() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"out", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stderr,
        b"err",
        t0 + Duration::from_millis(1),
    );
    feed.finish("a1");
    let streams: Vec<String> = seen
        .lock()
        .expect("lock")
        .iter()
        .map(|e| e.stream.clone())
        .collect();
    assert_eq!(streams, ["stdout", "stderr"]);
}

#[test]
fn the_held_text_is_bounded_and_the_oldest_goes_first() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"first", t0);
    let big = vec![b'x'; MIRROR_PENDING_BYTES * 3];
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        &big,
        t0 + Duration::from_millis(1),
    );
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"END",
        t0 + Duration::from_millis(2),
    );
    feed.finish("a1");
    let held = texts(&seen).pop().expect("held text");
    assert!(
        held.len() <= MIRROR_PENDING_BYTES,
        "held {} bytes",
        held.len()
    );
    assert!(held.ends_with("END"), "the newest text is kept");
}

#[test]
fn the_sudo_prompt_marker_never_reaches_the_window() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stderr, b"<SRX_SUDO_ab12>", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stderr,
        b"before <SRX_SUDO_ab12> after",
        t0 + Duration::from_millis(1),
    );
    feed.finish("a1");
    for text in texts(&seen) {
        assert!(!text.contains("SRX_SUDO"), "marker leaked: {text:?}");
    }
    assert!(texts(&seen).concat().contains("before  after"));
}

#[test]
fn bytes_that_are_not_text_are_shown_lossily_and_never_fail() {
    let (feed, seen) = feed();
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        &[0xff, 0xfe, b'o', b'k'],
        Instant::now(),
    );
    assert!(texts(&seen)[0].ends_with("ok"));
}

#[test]
fn a_panicking_sink_does_not_stop_the_action() {
    let feed = MirrorFeed::new(Arc::new(|_| panic!("window gone")));
    feed.push("c1", "a1", "conv", Stream::Stdout, b"hello", Instant::now());
    feed.finish("a1");
}

#[test]
fn a_feed_without_a_sink_is_silent() {
    let feed = MirrorFeed::silent();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"hello", Instant::now());
    feed.finish("a1");
}

#[test]
fn actions_do_not_mix() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stdout, b"A1", t0);
    feed.push("c1", "a2", "conv", Stream::Stdout, b"B1", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        b"A2",
        t0 + Duration::from_millis(1),
    );
    feed.push(
        "c1",
        "a2",
        "conv",
        Stream::Stdout,
        b"B2",
        t0 + Duration::from_millis(1),
    );
    feed.finish("a1");
    feed.finish("a2");
    let by_action = |id: &str| -> String {
        seen.lock()
            .expect("lock")
            .iter()
            .filter(|e| e.action_id == id)
            .map(|e| e.text.clone())
            .collect()
    };
    assert_eq!(by_action("a1"), "A1A2");
    assert_eq!(by_action("a2"), "B1B2");
}

#[test]
fn a_marker_split_over_two_chunks_is_still_hidden() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    feed.push("c1", "a1", "conv", Stream::Stderr, b"x <SRX_SU", t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stderr,
        b"DO_ab12> y",
        t0 + MIRROR_LATENCY,
    );
    feed.finish("a1");
    let all = texts(&seen).concat();
    assert!(!all.contains("SRX_SU"), "marker leaked: {all:?}");
    assert_eq!(all, "x  y");
}

#[test]
fn a_character_split_over_two_chunks_is_shown_whole() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    let bytes = "好".as_bytes();
    feed.push("c1", "a1", "conv", Stream::Stdout, &bytes[..2], t0);
    feed.push(
        "c1",
        "a1",
        "conv",
        Stream::Stdout,
        &bytes[2..],
        t0 + MIRROR_LATENCY,
    );
    feed.finish("a1");
    let all = texts(&seen).concat();
    assert_eq!(all, "好");
}

#[test]
fn ten_megabytes_make_few_events_and_lose_only_the_oldest() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    let chunk = vec![b'z'; 1024];
    let chunks = 10 * 1024;
    for i in 0..chunks {
        // 10 MB arriving over two seconds of the synthetic clock.
        let at = t0 + Duration::from_micros(u64::try_from(i).expect("small") * 200);
        feed.push("c1", "a1", "conv", Stream::Stdout, &chunk, at);
    }
    feed.finish("a1");
    let events = seen.lock().expect("lock").len();
    // One event per latency window, plus the first and the last.
    assert!(events <= 14, "{events} events for 2 s of output");
    assert!(seen
        .lock()
        .expect("lock")
        .iter()
        .all(|e| e.text.len() <= MIRROR_PENDING_BYTES));
}

#[test]
fn an_event_names_the_call_that_the_guard_was_given() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    {
        let _guard = feed.guard("a1", "call_7");
        feed.push("c1", "a1", "conv", Stream::Stdout, b"one", t0);
        feed.push(
            "c1",
            "a1",
            "conv",
            Stream::Stdout,
            b"two",
            t0 + Duration::from_millis(1),
        );
    }
    feed.push("c1", "a2", "conv", Stream::Stdout, b"other", t0);
    feed.finish("a2");
    let calls: Vec<(String, String)> = seen
        .lock()
        .expect("lock")
        .iter()
        .map(|e| (e.action_id.clone(), e.call_id.clone()))
        .collect();
    assert_eq!(
        calls,
        [
            ("a1".into(), "call_7".into()),
            ("a1".into(), "call_7".into()),
            ("a2".into(), String::new())
        ],
        "every event of a guarded action has its call; an action nobody registered has none"
    );
}

#[test]
fn a_finished_action_does_not_keep_its_call() {
    let (feed, seen) = feed();
    let t0 = Instant::now();
    drop(feed.guard("a1", "call_7"));
    feed.push("c1", "a1", "conv", Stream::Stdout, b"late", t0);
    feed.finish("a1");
    assert_eq!(seen.lock().expect("lock")[0].call_id, "");
}
