//! Line log: readable text lines with their time and their place in the raw
//! record (DESIGN.md 4.5).
//!
//! The input is the same bytes that go into `conn-<id>.jsonl`, in order. The
//! log drops control sequences, lets `\r` overwrite the current line, and
//! remembers for every line the byte offset where it began, so the UI can jump
//! back to the original bytes. The raw bytes are never changed here.

use std::collections::VecDeque;

use time::OffsetDateTime;

use crate::ansi::Stripper;

/// Finished lines kept in memory (`<SCROLLBACK_LINES>`, F-TERM-02). The same
/// value as `SCROLLBACK_LINES` in `ui/src/terminal/TerminalPanel.tsx`: the
/// window and the model keep the same amount of history. Older lines are only
/// in the session record.
pub const SCROLLBACK_LINES: usize = 10_000;

/// Longest line kept whole. A device that streams bytes without a newline
/// (binary garbage, a wrong baud rate) would otherwise grow one line without
/// limit; at this size the line is ended as if a newline had arrived.
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

/// One finished line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Text after sequences were removed and `\r` overwrites were applied.
    pub text: String,
    /// Host time of the chunk in which the line began.
    pub ts: OffsetDateTime,
    /// Offset of the line's first byte in the raw stream.
    pub offset: u64,
}

/// How raw bytes become text. Only the display changes, never the stored bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Utf8,
    Gbk,
}

pub struct LineLog {
    charset: Charset,
    stripper: Stripper,
    lines: VecDeque<Line>,
    max_lines: usize,
    /// Finished lines pushed out of `lines` because it was full.
    dropped: u64,
    /// The line being built: bytes after stripping, as a screen row of bytes.
    current: Vec<u8>,
    current_ts: Option<OffsetDateTime>,
    current_offset: u64,
    /// Cursor inside `current`, so `\r` followed by text overwrites from column 0.
    cursor: usize,
    /// Bytes fed so far, which is the offset of the next byte.
    consumed: u64,
}

impl LineLog {
    /// A log that keeps the newest `SCROLLBACK_LINES` finished lines.
    pub fn new(charset: Charset) -> Self {
        Self::with_max_lines(charset, SCROLLBACK_LINES)
    }

    /// A log that keeps the newest `max_lines` finished lines (at least 1).
    pub fn with_max_lines(charset: Charset, max_lines: usize) -> Self {
        Self {
            charset,
            stripper: Stripper::new(),
            lines: VecDeque::new(),
            max_lines: max_lines.max(1),
            dropped: 0,
            current: Vec::new(),
            current_ts: None,
            current_offset: 0,
            cursor: 0,
            consumed: 0,
        }
    }

    /// Feed the next raw chunk. `ts` is the host time of the read.
    pub fn feed(&mut self, ts: OffsetDateTime, chunk: &[u8]) {
        // Offsets count raw bytes, so each byte is stripped on its own to know
        // where in the raw stream it came from. The stripper keeps its state
        // between bytes, so a sequence cut anywhere is still removed.
        for (i, &raw) in chunk.iter().enumerate() {
            let at = self.consumed + i as u64;
            let kept = self.stripper.strip(&[raw]);
            for b in kept {
                self.push_byte(b, ts, at);
            }
        }
        self.consumed += chunk.len() as u64;
    }

    /// Finished lines still in memory, oldest first.
    pub fn lines(&self) -> &VecDeque<Line> {
        &self.lines
    }

    /// How many finished lines were pushed out of memory so far. The first
    /// line in `lines()` is number `dropped_lines()` counted from 0.
    pub fn dropped_lines(&self) -> u64 {
        self.dropped
    }

    /// The line still being written, if it has any content.
    pub fn pending(&self) -> Option<Line> {
        let ts = self.current_ts?;
        if self.current.is_empty() {
            return None;
        }
        Some(Line {
            text: decode(self.charset, &self.current),
            ts,
            offset: self.current_offset,
        })
    }

    /// Change how bytes are shown from now on. Lines already finished keep the
    /// text they were decoded with.
    pub fn set_charset(&mut self, charset: Charset) {
        self.charset = charset;
    }

    fn push_byte(&mut self, b: u8, ts: OffsetDateTime, at: u64) {
        if self.current_ts.is_none() {
            self.current_ts = Some(ts);
            self.current_offset = at;
        }
        match b {
            b'\n' => self.finish_line(),
            b'\r' => self.cursor = 0,
            0x08 => self.cursor = self.cursor.saturating_sub(1),
            _ => {
                if self.cursor < self.current.len() {
                    self.current[self.cursor] = b;
                } else {
                    self.current.push(b);
                }
                self.cursor += 1;
                if self.current.len() >= MAX_LINE_BYTES {
                    self.finish_line();
                }
            }
        }
    }

    fn push_line(&mut self, line: Line) {
        if self.lines.len() >= self.max_lines {
            self.lines.pop_front();
            self.dropped += 1;
        }
        self.lines.push_back(line);
    }

    fn finish_line(&mut self) {
        let ts = self.current_ts.take();
        let text = decode(self.charset, &self.current);
        // A line that held only a carriage return and a newline is still a
        // line: an empty prompt row is real output.
        if let Some(ts) = ts {
            self.push_line(Line {
                text,
                ts,
                offset: self.current_offset,
            });
        }
        self.current.clear();
        self.cursor = 0;
    }
}

fn decode(charset: Charset, bytes: &[u8]) -> String {
    let encoding = match charset {
        Charset::Utf8 => encoding_rs::UTF_8,
        Charset::Gbk => encoding_rs::GBK,
    };
    // Lossy: bad bytes become U+FFFD. The stored bytes are never touched.
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn t(sec: u8) -> OffsetDateTime {
        datetime!(2026-11-17 13:04:00 UTC) + time::Duration::seconds(i64::from(sec))
    }

    fn texts(log: &LineLog) -> Vec<&str> {
        log.lines().iter().map(|l| l.text.as_str()).collect()
    }

    fn fixture(name: &str) -> Vec<u8> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/transcripts");
        std::fs::read(dir.join(name)).unwrap()
    }

    #[test]
    fn plain_lines_are_split_on_lf_and_crlf() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"one\r\ntwo\nthree\r\n");

        assert_eq!(texts(&log), ["one", "two", "three"]);
        assert!(log.pending().is_none());
    }

    #[test]
    fn an_unfinished_line_is_pending_until_its_newline_arrives() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"login");

        assert!(log.lines().is_empty());
        assert_eq!(log.pending().unwrap().text, "login");

        log.feed(t(2), b": ok\r\n");
        assert_eq!(texts(&log), ["login: ok"]);
        assert!(log.pending().is_none());
    }

    #[test]
    fn each_line_records_the_byte_offset_where_it_began() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"ab\r\ncde\r\nf");

        let offsets: Vec<u64> = log.lines().iter().map(|l| l.offset).collect();
        assert_eq!(offsets, [0, 4]);
        assert_eq!(log.pending().unwrap().offset, 9);
    }

    #[test]
    fn offsets_count_raw_bytes_including_escape_sequences() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"\x1b[31mred\x1b[0m\r\nnext\r\n");

        // "\x1b[31m" 5 + "red" 3 + "\x1b[0m" 4 + "\r\n" 2 = 14
        assert_eq!(texts(&log), ["red", "next"]);
        assert_eq!(log.lines()[1].offset, 14);
    }

    #[test]
    fn a_line_keeps_the_time_of_the_chunk_where_it_began() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"start of line ");
        log.feed(t(9), b"end\r\n");

        assert_eq!(log.lines()[0].ts, t(1));
    }

    #[test]
    fn offsets_continue_across_chunks() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"abc\r");
        log.feed(t(2), b"\ndef\r\n");

        assert_eq!(texts(&log), ["abc", "def"]);
        assert_eq!(log.lines()[1].offset, 5);
    }

    #[test]
    fn carriage_return_overwrites_so_only_the_final_text_remains() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"loading 10%\rloading 50%\rloading 99%\r\n");

        assert_eq!(texts(&log), ["loading 99%"]);
    }

    #[test]
    fn a_shorter_overwrite_leaves_the_tail_of_the_longer_line() {
        // This is what a real terminal shows: "abcdef" then "\rxy" gives "xycdef".
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"abcdef\rxy\r\n");

        assert_eq!(texts(&log), ["xycdef"]);
    }

    #[test]
    fn a_carriage_return_directly_before_a_newline_changes_nothing() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"keep\r\n");

        assert_eq!(texts(&log), ["keep"]);
    }

    #[test]
    fn the_recorded_progress_bar_ends_as_one_line() {
        let raw = fixture("progress_bar_cr.bin");
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), &raw);

        let all: Vec<String> = log
            .lines()
            .iter()
            .map(|l| l.text.clone())
            .chain(log.pending().map(|l| l.text))
            .collect();
        let bar = all.iter().find(|l| l.contains('%')).expect("a bar line");
        assert!(bar.contains("100%"), "{bar}");
        assert!(!bar.contains(" 20%") && !bar.contains(" 40%"), "{bar}");
        assert!(all.iter().any(|l| l == "done"), "{all:?}");
    }

    #[test]
    fn backspace_moves_the_cursor_back_for_overwriting() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"abc\x08\x08X\r\n");

        assert_eq!(texts(&log), ["aXc"]);
    }

    #[test]
    fn utf8_text_is_decoded_and_a_cut_character_is_not_lost() {
        let mut log = LineLog::new(Charset::Utf8);
        let bytes = "设备\r\n".as_bytes();
        log.feed(t(1), &bytes[..4]);
        log.feed(t(2), &bytes[4..]);

        assert_eq!(texts(&log), ["设备"]);
    }

    #[test]
    fn invalid_utf8_becomes_a_replacement_character_not_an_error() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), b"a\xff\xfeb\r\n");

        let text = &log.lines()[0].text;
        assert!(text.starts_with('a') && text.ends_with('b'));
        assert!(text.contains('\u{fffd}'));
    }

    #[test]
    fn gbk_bytes_decode_to_chinese_and_the_input_bytes_are_untouched() {
        let gbk: Vec<u8> = vec![0xD6, 0xD0, 0xCE, 0xC4, b'\r', b'\n'];
        let copy = gbk.clone();
        let mut log = LineLog::new(Charset::Gbk);
        log.feed(t(1), &gbk);

        assert_eq!(texts(&log), ["中文"]);
        assert_eq!(gbk, copy, "feed must not alter the caller's bytes");
    }

    #[test]
    fn the_same_bytes_look_different_in_gbk_and_utf8() {
        let bytes = [0xD6, 0xD0, 0xCE, 0xC4, b'\r', b'\n'];
        let mut gbk = LineLog::new(Charset::Gbk);
        let mut utf8 = LineLog::new(Charset::Utf8);
        gbk.feed(t(1), &bytes);
        utf8.feed(t(1), &bytes);

        assert_ne!(gbk.lines()[0].text, utf8.lines()[0].text);
    }

    #[test]
    fn invalid_gbk_is_decoded_lossily() {
        let mut log = LineLog::new(Charset::Gbk);
        log.feed(t(1), &[b'a', 0xFF, 0xFF, b'b', b'\r', b'\n']);

        let text = &log.lines()[0].text;
        assert!(text.starts_with('a') && text.ends_with('b'), "{text}");
    }

    #[test]
    fn switching_charset_only_affects_later_lines() {
        let mut log = LineLog::new(Charset::Utf8);
        log.feed(t(1), "好\r\n".as_bytes());
        log.set_charset(Charset::Gbk);
        log.feed(t(2), &[0xD6, 0xD0, b'\r', b'\n']);

        assert_eq!(texts(&log), ["好", "中"]);
    }

    #[test]
    fn nul_and_other_control_bytes_do_not_panic() {
        let mut log = LineLog::new(Charset::Utf8);
        let all: Vec<u8> = (0..=255).collect();
        log.feed(t(1), &all);
        log.feed(t(2), &all);
        log.feed(t(3), b"\r\n");

        assert!(!log.lines().is_empty());
    }

    #[test]
    fn a_very_long_line_is_kept_whole() {
        let mut log = LineLog::new(Charset::Utf8);
        let long = vec![b'x'; 100_000];
        log.feed(t(1), &long);
        log.feed(t(1), b"\r\n");

        assert_eq!(log.lines()[0].text.len(), 100_000);
    }

    #[test]
    fn only_the_newest_lines_are_kept_and_the_dropped_ones_are_counted() {
        let mut log = LineLog::with_max_lines(Charset::Utf8, 3);
        log.feed(t(1), b"a\r\nb\r\nc\r\nd\r\ne\r\n");

        assert_eq!(texts(&log), ["c", "d", "e"]);
        assert_eq!(log.dropped_lines(), 2);
        // Offsets still point into the raw record.
        assert_eq!(log.lines()[0].offset, 6);
    }

    #[test]
    fn the_default_log_keeps_scrollback_lines() {
        let mut log = LineLog::new(Charset::Utf8);
        for _ in 0..SCROLLBACK_LINES + 5 {
            log.feed(t(1), b"x\n");
        }

        assert_eq!(log.lines().len(), SCROLLBACK_LINES);
        assert_eq!(log.dropped_lines(), 5);
    }

    #[test]
    fn a_line_without_a_newline_is_cut_at_the_byte_limit() {
        let mut log = LineLog::new(Charset::Utf8);
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..(MAX_LINE_BYTES / chunk.len()) * 3 {
            log.feed(t(1), &chunk);
        }

        assert_eq!(log.lines().len(), 3);
        assert!(log.lines().iter().all(|l| l.text.len() <= MAX_LINE_BYTES));
        assert!(log.pending().is_none_or(|l| l.text.len() <= MAX_LINE_BYTES));
    }
}
