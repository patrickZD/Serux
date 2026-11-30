//! Text log export of one `conn-<id>.jsonl` (DESIGN.md 4.14.5, F-AUD-05, AC-55).
//!
//! Reads the byte log one frame at a time and writes `<time> <dir> <text>` lines.
//! It never writes to the source and never holds the whole file in memory.

use std::io::{BufRead, Write};

use serux_types::frame::{Direction, FrameBody, LogFrame};
use time::{OffsetDateTime, UtcOffset};

use crate::frame_codec::decode_body;
use crate::StoreError;

/// Beijing time, UTC+8. The offset the app passes (DESIGN.md 4.14.5).
pub const BEIJING: UtcOffset = match UtcOffset::from_hms(8, 0, 0) {
    Ok(offset) => offset,
    Err(_) => UtcOffset::UTC,
};

/// The line written for a credential frame. Part of the file, so not translated.
pub const SECRET_LINE: &str = "[secret redacted]";

/// What an export found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportSummary {
    /// Lines written.
    pub lines: u64,
    /// True when the last line of the log was cut off by a crash and left out.
    pub dropped_partial_tail: bool,
}

/// `YYYY-MM-DDTHH:MM:SS.mmm+08:00`, milliseconds cut and not rounded.
pub fn format_time(ts: OffsetDateTime, offset: UtcOffset) -> String {
    let t = ts.to_offset(offset);
    let seconds = offset.whole_seconds();
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{sign}{:02}:{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.nanosecond() / 1_000_000,
        abs / 3600,
        abs % 3600 / 60,
    )
}

/// Bytes as text: valid UTF-8 stays, control characters and bytes that are not
/// UTF-8 become `\xNN`.
pub fn escape(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                escape_text(text, &mut out);
                break;
            }
            Err(e) => {
                let good = e.valid_up_to();
                if let Ok(text) = std::str::from_utf8(&rest[..good]) {
                    escape_text(text, &mut out);
                }
                // `None` means the input ends in the middle of a character:
                // everything left is bad.
                let bad = e.error_len().unwrap_or(rest.len() - good);
                for b in &rest[good..good + bad] {
                    push_hex(*b, &mut out);
                }
                rest = &rest[good + bad..];
            }
        }
    }
    out
}

fn escape_text(text: &str, out: &mut String) {
    for c in text.chars() {
        let code = u32::from(c);
        let control = (code < 0x20 && c != '\t') || code == 0x7f || (0x80..=0x9f).contains(&code);
        if control {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                push_hex(b, out);
            }
        } else {
            out.push(c);
        }
    }
}

fn push_hex(byte: u8, out: &mut String) {
    out.push_str(&format!("\\x{byte:02X}"));
}

/// The line being built, and where it began.
struct Pending {
    bytes: Vec<u8>,
    at: OffsetDateTime,
    dir: Direction,
}

fn arrow(dir: Direction) -> char {
    match dir {
        Direction::Rx => '<',
        Direction::Tx => '>',
    }
}

/// One line of the text log, as it is cut from the byte log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLine {
    pub at: OffsetDateTime,
    pub dir: Direction,
    /// Escaped text, or `SECRET_LINE`.
    pub text: String,
}

impl TextLine {
    /// The line as it is written in the file, without the line end.
    pub fn render(&self, offset: UtcOffset) -> String {
        format!(
            "{} {} {}",
            format_time(self.at, offset),
            arrow(self.dir),
            self.text
        )
    }
}

/// Why a line ended. Only the splitter knows it, and the screen view needs it
/// (DESIGN.md 4.14.7): a row cut short may go on in the next received line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineEnd {
    /// A line feed. A credential line counts as ended this way.
    Newline,
    /// The other side sent something, or a credential frame came, first.
    Cut,
    /// The record ended.
    Last,
}

/// A line as it is cut, before it is escaped.
pub(crate) struct RawLine {
    pub(crate) at: OffsetDateTime,
    pub(crate) dir: Direction,
    /// Every byte of the line, a `\r` before the line end included. `None` for
    /// a credential line, which has none.
    pub(crate) bytes: Option<Vec<u8>>,
    pub(crate) end: LineEnd,
}

impl RawLine {
    /// The line as the text log writes it. A `\r` right before the line end
    /// belongs to the line end and is not text.
    pub(crate) fn into_text(self) -> TextLine {
        let text = match &self.bytes {
            Some(bytes) => escape(bytes.strip_suffix(b"\r").unwrap_or(bytes)),
            None => SECRET_LINE.to_owned(),
        };
        TextLine {
            at: self.at,
            dir: self.dir,
            text,
        }
    }
}

/// Cuts frames into lines and hands each one to `sink`. The sink may stop the
/// read early by returning `false`.
struct Splitter<F: FnMut(RawLine) -> Result<bool, StoreError>> {
    sink: F,
    pending: Option<Pending>,
    lines: u64,
    stopped: bool,
}

impl<F: FnMut(RawLine) -> Result<bool, StoreError>> Splitter<F> {
    fn emit(&mut self, line: RawLine) -> Result<(), StoreError> {
        if self.stopped {
            return Ok(());
        }
        self.lines += 1;
        if !(self.sink)(line)? {
            self.stopped = true;
        }
        Ok(())
    }

    /// Give out the line in progress, saying why it ended.
    fn flush(&mut self, end: LineEnd) -> Result<(), StoreError> {
        let Some(line) = self.pending.take() else {
            return Ok(());
        };
        self.emit(RawLine {
            at: line.at,
            dir: line.dir,
            bytes: Some(line.bytes),
            end,
        })
    }

    fn frame(&mut self, frame: &LogFrame) -> Result<(), StoreError> {
        // Exec output is not terminal text: it has its own reader (`action_output`).
        if frame.ch.is_some() {
            return Ok(());
        }
        match &frame.body {
            FrameBody::SecretRedacted => {
                // The text so far is still given out, then the credential line.
                self.flush(LineEnd::Cut)?;
                self.emit(RawLine {
                    at: frame.ts,
                    dir: frame.dir,
                    bytes: None,
                    end: LineEnd::Newline,
                })
            }
            body => {
                let bytes = decode_body(body)?.unwrap_or_default();
                self.data(frame, &bytes)
            }
        }
    }

    fn data(&mut self, frame: &LogFrame, bytes: &[u8]) -> Result<(), StoreError> {
        if self.pending.as_ref().is_some_and(|p| p.dir != frame.dir) {
            self.flush(LineEnd::Cut)?;
        }
        for &b in bytes {
            let line = self.pending.get_or_insert_with(|| Pending {
                bytes: Vec::new(),
                at: frame.ts,
                dir: frame.dir,
            });
            if b == b'\n' {
                self.flush(LineEnd::Newline)?;
            } else {
                line.bytes.push(b);
            }
        }
        Ok(())
    }
}

/// Convert the log in `source` to text lines in `out`. `offset` is the time
/// zone the times are written in.
pub fn export_log<R: BufRead, W: Write>(
    source: R,
    out: &mut W,
    offset: UtcOffset,
) -> Result<ExportSummary, StoreError> {
    read_lines(source, |line| {
        writeln!(out, "{}", line.render(offset))?;
        Ok(true)
    })
}

/// Read the byte log in `source` and give each text line to `sink`, in order,
/// until the end or until `sink` returns `false`. The same cutting rules as the
/// export, so a search and an export agree on what a line is.
pub fn read_lines<R: BufRead, F: FnMut(TextLine) -> Result<bool, StoreError>>(
    source: R,
    mut sink: F,
) -> Result<ExportSummary, StoreError> {
    read_raw_lines(source, |line| sink(line.into_text()))
}

/// [`read_lines`] before escaping, with how each line ended. Same cutting
/// rules, same numbering; the screen view (`screen_log`) is built on it.
pub(crate) fn read_raw_lines<R: BufRead, F: FnMut(RawLine) -> Result<bool, StoreError>>(
    mut source: R,
    sink: F,
) -> Result<ExportSummary, StoreError> {
    let mut writer = Splitter {
        sink,
        pending: None,
        lines: 0,
        stopped: false,
    };
    let mut dropped_partial_tail = false;
    let mut buf = Vec::new();
    let mut number = 0usize;
    while !writer.stopped {
        buf.clear();
        if source.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        number += 1;
        let whole = buf.last() == Some(&b'\n');
        let parsed = serde_json::from_slice::<LogFrame>(&buf);
        match parsed {
            Ok(frame) => writer.frame(&frame)?,
            // Only a last line with no newline can be a crash leftover.
            Err(_) if !whole => dropped_partial_tail = true,
            Err(e) => {
                return Err(StoreError::CorruptFrame {
                    line: number,
                    reason: e.to_string(),
                })
            }
        }
    }
    writer.flush(LineEnd::Last)?;
    Ok(ExportSummary {
        lines: writer.lines,
        dropped_partial_tail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{data_frame, secret_frame};
    use time::macros::datetime;

    fn t(sec: u8, ms: u32) -> OffsetDateTime {
        datetime!(2026-11-20 00:00:00 UTC)
            .replace_second(sec)
            .expect("sec")
            .replace_millisecond(ms as u16)
            .expect("ms")
    }

    fn log(frames: &[LogFrame]) -> Vec<u8> {
        let mut out = Vec::new();
        for f in frames {
            out.extend(serde_json::to_vec(f).expect("json"));
            out.push(b'\n');
        }
        out
    }

    fn run(bytes: &[u8]) -> (String, ExportSummary) {
        let mut out = Vec::new();
        let s = export_log(bytes, &mut out, BEIJING).expect("export");
        (String::from_utf8(out).expect("utf8"), s)
    }

    fn rx(sec: u8, bytes: &[u8]) -> LogFrame {
        data_frame(Direction::Rx, t(sec, 5), bytes)
    }

    fn tx(sec: u8, bytes: &[u8]) -> LogFrame {
        data_frame(Direction::Tx, t(sec, 5), bytes)
    }

    #[test]
    fn exec_output_frames_are_not_part_of_the_terminal_text() {
        let exec = crate::frame_codec::exec_frame(
            "a1",
            serux_types::frame::Stream::Stdout,
            t(2, 5),
            b"from exec\n",
        );
        let (text, _) = run(&log(&[rx(1, b"before\n"), exec, rx(3, b"after\n")]));
        assert!(text.contains("before") && text.contains("after"));
        assert!(!text.contains("from exec"));
    }

    fn collect(bytes: &[u8]) -> Vec<TextLine> {
        let mut out = Vec::new();
        read_lines(bytes, |l| {
            out.push(l);
            Ok(true)
        })
        .expect("read");
        out
    }

    #[test]
    fn read_lines_gives_the_same_lines_the_export_writes() {
        let bytes = log(&[
            rx(1, b"login: "),
            tx(2, b"root\r\n"),
            secret_frame(Direction::Tx, t(3, 5)),
            rx(4, b"a\x00\xD6\xD0\nlast"),
        ]);
        let (text, _) = run(&bytes);

        let again: String = collect(&bytes)
            .iter()
            .map(|l| format!("{}\n", l.render(BEIJING)))
            .collect();

        assert_eq!(again, text);
    }

    #[test]
    fn a_line_carries_its_time_direction_and_escaped_text() {
        let lines = collect(&log(&[rx(1, b"a\x1b\n")]));

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].dir, Direction::Rx);
        assert_eq!(lines[0].at, t(1, 5));
        assert_eq!(lines[0].text, "a\\x1B");
    }

    #[test]
    fn reading_stops_when_the_sink_says_stop() {
        let frames: Vec<LogFrame> = (0..100).map(|_| rx(1, b"x\n")).collect();
        let mut seen = 0;

        let s = read_lines(&log(&frames)[..], |_| {
            seen += 1;
            Ok(seen < 3)
        })
        .expect("read");

        assert_eq!(seen, 3);
        assert_eq!(s.lines, 3);
    }

    #[test]
    fn an_error_from_the_sink_ends_the_read_with_that_error() {
        let result = read_lines(&log(&[rx(1, b"a\nb\n")])[..], |_| {
            Err(StoreError::NotFound("stop".into()))
        });

        assert!(matches!(result, Err(StoreError::NotFound(_))));
    }

    #[test]
    fn a_time_is_written_in_beijing_time_with_milliseconds() {
        let at = datetime!(2026-11-20 16:30:05.123987 UTC);

        assert_eq!(format_time(at, BEIJING), "2026-11-21T00:30:05.123+08:00");
    }

    #[test]
    fn milliseconds_are_cut_not_rounded() {
        let at = datetime!(2026-11-20 00:00:00.9999 UTC);

        assert_eq!(format_time(at, BEIJING), "2026-11-20T08:00:00.999+08:00");
    }

    #[test]
    fn another_offset_is_written_with_its_sign() {
        let west = UtcOffset::from_hms(-5, -30, 0).expect("offset");

        assert!(format_time(datetime!(2026-11-20 12:00 UTC), west).ends_with("-05:30"));
        assert!(format_time(datetime!(2026-11-20 12:00 UTC), UtcOffset::UTC).ends_with("+00:00"));
    }

    #[test]
    fn a_received_line_has_a_time_a_left_arrow_and_the_text() {
        let (text, s) = run(&log(&[rx(1, b"login: \n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < login: \n");
        assert_eq!(s.lines, 1);
    }

    #[test]
    fn a_sent_line_has_a_right_arrow() {
        let (text, _) = run(&log(&[tx(1, b"root\n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 > root\n");
    }

    #[test]
    fn a_line_split_over_frames_takes_the_time_of_the_frame_it_began_in() {
        let (text, _) = run(&log(&[rx(1, b"Pass"), rx(2, b"word: \n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < Password: \n");
    }

    #[test]
    fn two_lines_in_one_frame_share_that_frames_time() {
        let (text, s) = run(&log(&[rx(1, b"a\nb\n")]));

        assert_eq!(
            text,
            "2026-11-20T08:00:01.005+08:00 < a\n2026-11-20T08:00:01.005+08:00 < b\n"
        );
        assert_eq!(s.lines, 2);
    }

    #[test]
    fn a_change_of_direction_ends_the_line() {
        let (text, _) = run(&log(&[rx(1, b"login: "), tx(2, b"root\n")]));

        assert_eq!(
            text,
            "2026-11-20T08:00:01.005+08:00 < login: \n2026-11-20T08:00:02.005+08:00 > root\n"
        );
    }

    #[test]
    fn a_carriage_return_before_the_line_end_is_not_text() {
        let (text, _) = run(&log(&[rx(1, b"ok\r\n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < ok\n");
    }

    #[test]
    fn a_carriage_return_and_line_feed_in_different_frames_still_join() {
        let (text, _) = run(&log(&[rx(1, b"ok\r"), rx(2, b"\n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < ok\n");
    }

    #[test]
    fn a_carriage_return_inside_a_line_is_written_as_a_byte() {
        let (text, _) = run(&log(&[rx(1, b"50%\r60%\n")]));

        assert!(text.ends_with("< 50%\\x0D60%\n"), "{text}");
    }

    #[test]
    fn an_empty_line_is_written_with_no_text() {
        let (text, _) = run(&log(&[rx(1, b"\n")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < \n");
    }

    #[test]
    fn the_last_line_is_written_even_when_it_has_no_line_end() {
        let (text, s) = run(&log(&[rx(1, b"prompt# ")]));

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < prompt# \n");
        assert_eq!(s.lines, 1);
    }

    #[test]
    fn nul_escape_and_other_control_bytes_are_written_as_hex() {
        let (text, _) = run(&log(&[rx(1, b"a\x00b\x1b[0mc\x7f\x08\n")]));

        assert!(text.ends_with("< a\\x00b\\x1B[0mc\\x7F\\x08\n"), "{text}");
    }

    #[test]
    fn a_tab_stays_a_tab() {
        assert_eq!(escape(b"a\tb"), "a\tb");
    }

    #[test]
    fn gbk_bytes_are_written_one_by_one_as_hex() {
        // "中" in GBK is D6 D0.
        assert_eq!(escape(&[0xD6, 0xD0, b'A']), "\\xD6\\xD0A");
    }

    #[test]
    fn valid_utf8_text_is_left_as_it_is() {
        assert_eq!(escape("中文 ok é".as_bytes()), "中文 ok é");
    }

    #[test]
    fn a_character_cut_off_at_the_end_is_hex_not_dropped() {
        // First two bytes of the three-byte "中".
        assert_eq!(escape(&[b'a', 0xE4, 0xB8]), "a\\xE4\\xB8");
    }

    #[test]
    fn bad_bytes_between_good_text_keep_the_good_text_in_order() {
        assert_eq!(escape(b"ab\xFFcd\xC3"), "ab\\xFFcd\\xC3");
    }

    #[test]
    fn a_c1_control_character_is_written_as_the_bytes_it_is_made_of() {
        // U+0085 is C2 85 in UTF-8.
        assert_eq!(escape("a\u{85}b".as_bytes()), "a\\xC2\\x85b");
    }

    #[test]
    fn a_backslash_is_left_alone() {
        assert_eq!(escape(b"C:\\dir \\x41"), "C:\\dir \\x41");
    }

    #[test]
    fn a_character_split_over_two_frames_is_whole_in_the_text() {
        let (text, _) = run(&log(&[rx(1, &[0xE4, 0xB8]), rx(1, &[0xAD, b'\n'])]));

        assert!(text.ends_with("< 中\n"), "{text}");
    }

    #[test]
    fn a_credential_frame_is_one_line_with_no_length_and_no_bytes() {
        let (text, _) = run(&log(&[secret_frame(Direction::Tx, t(3, 5))]));

        assert_eq!(text, "2026-11-20T08:00:03.005+08:00 > [secret redacted]\n");
    }

    #[test]
    fn a_line_in_progress_is_written_before_a_credential_line() {
        let (text, _) = run(&log(&[
            rx(1, b"Password: "),
            secret_frame(Direction::Tx, t(2, 5)),
            rx(3, b"\n"),
        ]));

        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].ends_with("< Password: "));
        assert!(lines[1].ends_with("> [secret redacted]"));
        assert!(lines[2].ends_with("< "));
    }

    #[test]
    fn an_empty_log_gives_an_empty_file() {
        let (text, s) = run(b"");

        assert_eq!(text, "");
        assert_eq!(s.lines, 0);
        assert!(!s.dropped_partial_tail);
    }

    #[test]
    fn a_last_line_cut_off_by_a_crash_is_left_out_and_said_so() {
        let mut bytes = log(&[rx(1, b"ok\n")]);
        bytes.extend(br#"{"v":1,"ts":"2026-11"#);

        let (text, s) = run(&bytes);

        assert_eq!(text, "2026-11-20T08:00:01.005+08:00 < ok\n");
        assert!(s.dropped_partial_tail);
    }

    #[test]
    fn a_damaged_line_in_the_middle_is_an_error_with_its_line_number() {
        let mut bytes = log(&[rx(1, b"ok\n")]);
        bytes.extend(b"not json\n");
        bytes.extend(log(&[rx(2, b"x\n")]));

        let err = export_log(&bytes[..], &mut Vec::new(), BEIJING).expect_err("error");

        assert!(
            matches!(err, StoreError::CorruptFrame { line: 2, .. }),
            "{err}"
        );
    }

    #[test]
    fn a_frame_with_bad_base64_is_an_error_not_a_guess() {
        let bytes = br#"{"v":1,"ts":"2026-11-20T00:00:00Z","dir":"rx","kind":"data","enc":"b64","data":"!!!"}
"#;

        assert!(export_log(&bytes[..], &mut Vec::new(), BEIJING).is_err());
    }

    #[test]
    fn a_write_that_fails_is_an_error() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("disk full"))
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let result = export_log(&log(&[rx(1, b"a\n")])[..], &mut Full, BEIJING);

        assert!(matches!(result, Err(StoreError::Io(_))));
    }

    #[test]
    fn the_source_file_is_unchanged_and_is_only_read() {
        use sha2::{Digest, Sha256};
        let dir = crate::testutil::TempDir::new();
        let path = dir.path().join("conn-com-x.jsonl");
        std::fs::write(&path, log(&[rx(1, b"a\x00\xD6\xD0\n"), tx(2, b"b\n")])).expect("write");
        let before = Sha256::digest(std::fs::read(&path).expect("read"));

        let file = std::io::BufReader::new(std::fs::File::open(&path).expect("open"));
        export_log(file, &mut Vec::new(), BEIJING).expect("export");

        let after = Sha256::digest(std::fs::read(&path).expect("read"));
        assert_eq!(before, after);
    }

    #[test]
    fn a_long_log_is_read_a_frame_at_a_time() {
        // 20 000 frames: the point is that it finishes and counts every line.
        let frames: Vec<LogFrame> = (0..20_000).map(|_| rx(1, b"x\n")).collect();

        let (_, s) = run(&log(&frames));

        assert_eq!(s.lines, 20_000);
    }
}
