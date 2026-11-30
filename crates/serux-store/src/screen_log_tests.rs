use super::*;
use crate::export_log::{export_log, read_lines, BEIJING};
use crate::frame_codec::{data_frame, secret_frame};
use crate::search_log::{search_with, window, Options};
use serux_types::frame::Direction;
use time::macros::datetime;

const SESSION: &str = include_str!("../../../tests/fixtures/screen/typed-session.json");
/// The text log of `SESSION` as the export wrote it before screen lines existed.
const SESSION_EXPORT: &str =
    include_str!("../../../tests/fixtures/screen/typed-session.export.txt");

fn fixture() -> serde_json::Value {
    serde_json::from_str(SESSION).expect("fixture")
}

fn at(n: usize) -> time::OffsetDateTime {
    datetime!(2026-11-23 02:00:00 UTC) + time::Duration::seconds(n as i64)
}

fn log(frames: &[(Direction, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (n, (dir, bytes)) in frames.iter().enumerate() {
        out.extend(serde_json::to_vec(&data_frame(*dir, at(n), bytes)).expect("json"));
        out.push(b'\n');
    }
    out
}

/// The fixture's frames as a byte log: frame n at 10:00:nn Beijing time.
fn session_log() -> Vec<u8> {
    let fixture = fixture();
    let frames: Vec<(Direction, &[u8])> = fixture["frames"]
        .as_array()
        .expect("frames")
        .iter()
        .map(|f| match (f["rx"].as_str(), f["tx"].as_str()) {
            (Some(text), None) => (Direction::Rx, text.as_bytes()),
            (None, Some(text)) => (Direction::Tx, text.as_bytes()),
            _ => panic!("a frame is neither rx nor tx: {f}"),
        })
        .collect();
    log(&frames)
}

fn all(bytes: &[u8]) -> Vec<ScreenLine> {
    screen_window(bytes, 0, u64::MAX, usize::MAX).expect("screen lines")
}

/// (first, count, text) of each screen line.
fn rows(lines: &[ScreenLine]) -> Vec<(u64, u64, &str)> {
    lines
        .iter()
        .map(|s| (s.first, s.count, s.line.text.as_str()))
        .collect()
}

#[test]
fn the_export_of_a_typed_session_is_byte_for_byte_what_it_was() {
    let mut out = Vec::new();
    export_log(&session_log()[..], &mut out, BEIJING).expect("export");

    // A checkout may turn the golden file's line ends into CR LF; the export writes LF.
    assert_eq!(
        String::from_utf8(out).expect("utf8"),
        SESSION_EXPORT.replace("\r\n", "\n")
    );
}

#[test]
fn record_lines_and_a_plain_window_are_still_cut_at_every_turn() {
    let bytes = session_log();
    let mut count = 0;
    read_lines(&bytes[..], |_| {
        count += 1;
        Ok(true)
    })
    .expect("read");

    assert_eq!(count, 36);
    let w = window(&bytes[..], 0, 3).expect("window");
    let texts: Vec<&str> = w.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts[1..], ["I", "I"]);
}

#[test]
fn the_screen_lines_of_a_typed_session_are_the_rows_the_terminal_showed() {
    let got = all(&session_log());

    let fixture = fixture();
    let want = fixture["screen"].as_array().expect("screen");
    assert_eq!(got.len(), want.len());
    for (s, w) in got.iter().zip(want) {
        assert_eq!(s.first, w["line"].as_u64().expect("line"), "{w}");
        assert_eq!(s.count, w["span"].as_u64().expect("span"), "{w}");
        assert_eq!(
            crate::export_log::format_time(s.line.at, BEIJING),
            w["time"],
            "{w}"
        );
        assert_eq!(s.line.dir, Direction::Rx, "{w}");
        assert_eq!(s.line.text, w["text"].as_str().expect("text"), "{w}");
    }
}

#[test]
fn rows_that_end_in_two_carriage_returns_and_grep_colours_are_plain_text() {
    let bytes = log(&[
        (
            Direction::Rx,
            b"\x1b[?2004l\r\x1b[01;31m\x1b[Kwlan\x1b[m\x1b[K  8429568  0\r\r\n",
        ),
        (
            Direction::Rx,
            b"cfg80211  946176  1 \x1b[01;31m\x1b[Kwlan\x1b[m\x1b[K\r\r\n",
        ),
    ]);

    assert_eq!(
        rows(&all(&bytes)),
        [
            (0, 1, "wlan  8429568  0"),
            (1, 1, "cfg80211  946176  1 wlan")
        ]
    );
}

#[test]
fn a_command_typed_key_by_key_with_two_backspaces_is_one_row_over_all_its_lines() {
    let mut frames: Vec<(Direction, &[u8])> = vec![(Direction::Rx, b"$ ")];
    for (sent, echo) in [
        (&b"X"[..], &b"X"[..]),
        (b"\x7f", b"\x08\x1b[K"),
        (b"l", b"l"),
        (b"s", b"s"),
        (b"\x7f", b"\x08\x1b[K"),
        (b"s", b"s"),
        (b"\r", b"\r\n"),
    ] {
        frames.push((Direction::Tx, sent));
        frames.push((Direction::Rx, echo));
    }
    frames.push((Direction::Rx, b"file\r\n"));

    let lines = all(&log(&frames));

    // 1 prompt line, 7 keys sent and 7 echoes, then the output line.
    assert_eq!(rows(&lines), [(0, 15, "$ ls"), (15, 1, "file")]);
    assert_eq!(lines[0].line.at, at(0));
}

#[test]
fn a_pasted_command_is_one_row_of_three_lines() {
    let bytes = log(&[
        (Direction::Rx, b"$ "),
        (Direction::Tx, b"ip -br a\r"),
        (Direction::Rx, b"ip -br a\r\n"),
        (Direction::Rx, b"lo  UNKNOWN\r\n"),
    ]);

    assert_eq!(
        rows(&all(&bytes)),
        [(0, 3, "$ ip -br a"), (3, 1, "lo  UNKNOWN")]
    );
}

#[test]
fn sent_lines_no_echo_followed_stand_on_their_own_after_the_row() {
    let bytes = log(&[
        (Direction::Rx, b"$ "),
        (Direction::Tx, b"ls\n"),
        (Direction::Tx, b"pwd\n"),
    ]);

    let lines = all(&bytes);

    assert_eq!(rows(&lines), [(0, 1, "$"), (1, 1, "ls"), (2, 1, "pwd")]);
    assert_eq!(lines[1].line.dir, Direction::Tx);
}

#[test]
fn a_sent_line_with_no_row_open_is_its_own_line_with_the_record_text() {
    let bytes = log(&[(Direction::Rx, b"done\n"), (Direction::Tx, b"\x7f")]);

    assert_eq!(rows(&all(&bytes)), [(0, 1, "done"), (1, 1, "\\x7F")]);
}

#[test]
fn a_credential_typed_into_a_row_is_inside_it_and_never_in_its_text() {
    let mut bytes = log(&[(Direction::Rx, b"Password: ")]);
    bytes.extend(serde_json::to_vec(&secret_frame(Direction::Tx, at(1))).expect("json"));
    bytes.push(b'\n');
    bytes.extend(
        serde_json::to_vec(&data_frame(Direction::Rx, at(2), b"\r\nok\r\n")).expect("json"),
    );
    bytes.push(b'\n');

    assert_eq!(rows(&all(&bytes)), [(0, 3, "Password:"), (3, 1, "ok")]);
}

#[test]
fn a_row_stops_gathering_at_its_byte_limit() {
    let long = vec![b'x'; MAX_ROW_BYTES];
    let bytes = log(&[
        (Direction::Rx, &long),
        (Direction::Tx, b"y"),
        (Direction::Rx, b"y\n"),
    ]);

    let lines = all(&bytes);

    // The full row ends there, so the key sent after it stands alone and the echo starts a new row.
    assert_eq!(lines.len(), 3);
    assert_eq!((lines[0].first, lines[0].count), (0, 1));
    assert_eq!(rows(&lines[1..]), [(1, 1, "y"), (2, 1, "y")]);
    assert_eq!(lines[1].line.dir, Direction::Tx);
}

#[test]
fn a_window_starts_at_its_line_and_holds_at_most_what_is_asked() {
    let bytes = session_log();

    let w = screen_window(&bytes[..], 27, u64::MAX, 3).expect("window");

    let firsts: Vec<u64> = w.iter().map(|s| s.first).collect();
    assert_eq!(firsts, [27, 28, 29]);
    assert!(screen_window(&bytes[..], 0, u64::MAX, 0)
        .expect("w")
        .is_empty());
}

#[test]
fn a_range_of_record_lines_is_cut_at_its_end_even_inside_a_row() {
    let bytes = session_log();

    let whole = screen_window(&bytes[..], 0, 29, 500).expect("range");
    let cut = screen_window(&bytes[..], 0, 10, 500).expect("range");

    assert_eq!(
        rows(&whole),
        [
            (0, 27, "user@ubuntu:~$ ip -br a"),
            (27, 1, "lo               UNKNOWN        127.0.0.1/8 ::1/128"),
            (
                28,
                1,
                "eth0             UP             192.0.2.10/24 2001:db8::10/64"
            ),
        ]
    );
    // Lines 0 to 9: the prompt, "IP" typed and taken back, then the key "i" sent with no echo yet.
    assert_eq!(rows(&cut), [(0, 9, "user@ubuntu:~$"), (9, 1, "i")]);
}

#[test]
fn a_screen_search_finds_a_typed_command_that_a_record_search_cannot() {
    let bytes = session_log();
    let screen = Options {
        screen: true,
        ..Options::default()
    };

    let found = search_with(&bytes[..], "ip -br a", 10, screen).expect("search");
    let plain = search_with(&bytes[..], "ip -br a", 10, Options::default()).expect("search");

    let hits: Vec<(u64, u64)> = found.hits.iter().map(|h| (h.line, h.count)).collect();
    assert_eq!(hits, [(0, 27)]);
    assert!(plain.hits.is_empty());
}

#[test]
fn a_record_search_hit_covers_one_line() {
    let found = search_with(&session_log()[..], "cfg80211", 10, Options::default()).expect("s");

    let hits: Vec<(u64, u64)> = found.hits.iter().map(|h| (h.line, h.count)).collect();
    assert_eq!(hits, [(33, 1)]);
}
