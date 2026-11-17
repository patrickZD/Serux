//! The screen model behind a trait (plan decision D5, ADR-0009).
//!
//! Other crates see `Emulator` and `ScreenSnapshot`, never the library that
//! sits behind them. Swapping the library changes `emulator.rs` only.

use std::fmt;

/// A copy of what the terminal shows at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenSnapshot {
    /// One entry per row, trailing spaces removed. Always `rows` entries.
    pub lines: Vec<String>,
    /// Zero-based cursor row and column.
    pub cursor: (u16, u16),
    /// True while a full-screen program (vim, htop, UEFI setup) owns the screen.
    pub alt_screen: bool,
    pub rows: u16,
    pub cols: u16,
}

impl ScreenSnapshot {
    /// The text of the screen, rows joined by `\n`, trailing blank rows removed.
    pub fn text(&self) -> String {
        let mut text = self.lines.join("\n");
        text.truncate(text.trim_end().len());
        text
    }

    /// The text of the row the cursor is on. A shell prompt usually lives here.
    pub fn cursor_line(&self) -> &str {
        self.lines
            .get(usize::from(self.cursor.0))
            .map_or("", String::as_str)
    }
}

/// Why a size was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeError {
    /// Rows and columns must both be at least 1.
    Zero,
}

impl fmt::Display for SizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SizeError::Zero => write!(f, "terminal size must be at least 1x1"),
        }
    }
}

impl std::error::Error for SizeError {}

/// A headless terminal that receives the same bytes as the on-screen terminal.
pub trait Emulator: Send {
    /// Feed bytes read from the device.
    fn process(&mut self, bytes: &[u8]);
    fn snapshot(&self) -> ScreenSnapshot;
    /// Follow the size of the on-screen terminal.
    fn resize(&mut self, rows: u16, cols: u16) -> Result<(), SizeError>;
}

/// The terminal Serux uses, with `scrollback` lines of history.
pub fn new_emulator(
    rows: u16,
    cols: u16,
    scrollback: usize,
) -> Result<Box<dyn Emulator>, SizeError> {
    crate::emulator::build(rows, cols, scrollback)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/transcripts");
        std::fs::read(dir.join(name)).unwrap()
    }

    /// Bytes before the last "leave alternate screen" sequence.
    fn before_leaving_alt_screen(bytes: &[u8]) -> &[u8] {
        let leave = b"\x1b[?1049l";
        let at = bytes
            .windows(leave.len())
            .rposition(|w| w == leave)
            .unwrap();
        &bytes[..at]
    }

    fn emulator() -> Box<dyn Emulator> {
        new_emulator(24, 80, 100).unwrap()
    }

    #[test]
    fn a_fresh_screen_is_empty_with_the_requested_size() {
        let snap = emulator().snapshot();

        assert_eq!((snap.rows, snap.cols), (24, 80));
        assert_eq!(snap.lines.len(), 24);
        assert_eq!(snap.text(), "");
        assert_eq!(snap.cursor, (0, 0));
        assert!(!snap.alt_screen);
    }

    #[test]
    fn text_and_the_cursor_follow_the_bytes() {
        let mut e = emulator();
        e.process(b"login: ");
        let snap = e.snapshot();

        assert_eq!(snap.lines[0], "login:");
        assert_eq!(snap.cursor, (0, 7));
        assert_eq!(snap.cursor_line(), "login:");
    }

    #[test]
    fn the_cursor_line_is_the_prompt_row_after_output() {
        let mut e = emulator();
        e.process(b"ls\r\nfile_a  file_b\r\nuser@board:~$ ");

        assert_eq!(e.snapshot().cursor_line(), "user@board:~$");
    }

    #[test]
    fn bytes_split_anywhere_give_the_same_screen_as_one_piece() {
        let raw = fixture("htop_one_screen.bin");
        let mut whole = emulator();
        whole.process(&raw);
        let mut parts = emulator();
        for chunk in raw.chunks(7) {
            parts.process(chunk);
        }

        assert_eq!(parts.snapshot(), whole.snapshot());
    }

    #[test]
    fn vim_is_on_the_alternate_screen_and_leaves_it() {
        let raw = fixture("vim_open_exit.bin");
        let mut e = emulator();
        e.process(before_leaving_alt_screen(&raw));
        assert!(
            e.snapshot().alt_screen,
            "vim should hold the alternate screen"
        );
        assert!(e.snapshot().text().contains("hello"));

        let mut e = emulator();
        e.process(&raw);
        assert!(!e.snapshot().alt_screen, "vim exited");
    }

    #[test]
    fn htop_screen_matches_the_expected_rows() {
        let raw = fixture("htop_one_screen.bin");
        let cleanup = b"\x1b[24d\x1b[J";
        let shown = before_leaving_alt_screen(&raw);
        let at = shown
            .windows(cleanup.len())
            .rposition(|w| w == cleanup)
            .unwrap();
        let mut e = emulator();
        e.process(&shown[..at]);
        let snap = e.snapshot();

        assert!(snap.alt_screen);
        // Row 0 is blank, the CPU bars take rows 1 to 3, memory starts on row 4.
        assert!(
            snap.lines[4].contains("Mem[")
                && snap.lines[4].contains("Tasks: 30, 11 thr; 1 running")
        );
        assert!(snap.lines[5].contains("Swp[") && snap.lines[5].contains("Load average:"));
        assert!(snap.lines[8].contains("PID USER") && snap.lines[8].contains("Command"));
        assert!(snap.lines[23].contains("F10") && snap.lines[23].contains("Quit"));
    }

    #[test]
    fn a_progress_bar_shows_only_its_final_state() {
        let mut e = emulator();
        e.process(&fixture("progress_bar_cr.bin"));
        let snap = e.snapshot();

        assert!(snap.lines[0].contains("100%"), "{:?}", snap.lines[0]);
        assert!(!snap.lines[0].contains(" 40%"));
        assert_eq!(snap.lines[1], "done");
    }

    #[test]
    fn wide_characters_read_back_without_extra_spaces() {
        let mut e = emulator();
        e.process(&fixture("cjk_wide.bin"));
        let snap = e.snapshot();

        assert_eq!(snap.lines[0], "设备名称：测试板");
        assert_eq!(snap.lines[1], "温度：45℃ 状态：正常");
        assert_eq!(snap.lines[2], "abc中文def");
    }

    #[test]
    fn resize_changes_the_size_and_keeps_the_text() {
        let mut e = emulator();
        e.process(b"keep me\r\n");
        e.resize(30, 100).unwrap();
        let snap = e.snapshot();

        assert_eq!((snap.rows, snap.cols), (30, 100));
        assert_eq!(snap.lines.len(), 30);
        assert_eq!(snap.lines[0], "keep me");
    }

    #[test]
    fn a_zero_size_is_refused_everywhere() {
        assert!(matches!(new_emulator(0, 80, 0), Err(SizeError::Zero)));
        assert!(matches!(new_emulator(24, 0, 0), Err(SizeError::Zero)));
        let mut e = emulator();
        assert_eq!(e.resize(0, 10), Err(SizeError::Zero));
        assert_eq!(e.resize(10, 0), Err(SizeError::Zero));
        assert_eq!(e.snapshot().rows, 24, "a refused resize changes nothing");
    }

    #[test]
    fn garbage_bytes_do_not_panic() {
        let mut e = emulator();
        let all: Vec<u8> = (0..=255).collect();
        for _ in 0..4 {
            e.process(&all);
        }
        e.process(b"\x1b[999999;999999H\x1b[?1049h\x1b[2J");

        assert_eq!(e.snapshot().lines.len(), 24);
    }

    #[test]
    fn the_snapshot_is_a_copy_not_a_view() {
        let mut e = emulator();
        e.process(b"first");
        let before = e.snapshot();
        e.process(b"\r\nsecond");

        assert_eq!(before.lines[0], "first");
        assert_eq!(before.lines[1], "");
    }

    #[test]
    fn the_emulator_can_be_moved_to_another_thread() {
        let mut e = emulator();
        let handle = std::thread::spawn(move || {
            e.process(b"from a thread");
            e.snapshot().lines[0].clone()
        });

        assert_eq!(handle.join().unwrap(), "from a thread");
    }
}
