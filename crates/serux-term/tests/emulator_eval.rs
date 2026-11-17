//! Emulator evaluation (T8, AC-57). Feeds the same recorded byte streams to
//! `alacritty_terminal` and `vt100`, then compares their screen snapshots and
//! alt-screen detection. The fixtures were recorded in WSL through a pty at
//! 80x24 and sanitized before they were committed.
//!
//! The test asserts invariants both libraries must honour, and `report` prints
//! a side by side summary for the ADR.

use std::fs;
use std::path::PathBuf;

const COLS: usize = 80;
const ROWS: usize = 24;

fn fixtures_dir() -> PathBuf {
    // CARGO_MANIFEST_DIR is crates/serux-term/
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("tests/fixtures/transcripts")
}

fn load(name: &str) -> Vec<u8> {
    fs::read(fixtures_dir().join(name)).expect(name)
}

/// What one library saw for one fixture.
struct Snapshot {
    name: &'static str,
    screen: String,
    alt_screen: bool,
    wide_cells: usize,
}

fn snapshot_vt100(bytes: &[u8]) -> Snapshot {
    let rows = std::num::NonZeroU16::new(ROWS as u16).unwrap();
    let cols = std::num::NonZeroU16::new(COLS as u16).unwrap();
    let mut parser = vt100::Parser::new(rows, cols, 0);
    parser.process(bytes);
    let screen = parser.screen();
    let mut text = String::new();
    let mut wide_cells = 0;
    for row in 0..ROWS {
        for col in 0..COLS {
            let Some(cell) = screen.cell(row as u16, col as u16) else {
                continue;
            };
            let ch = cell.contents();
            if ch.is_empty() {
                text.push(' ');
            } else {
                text.push_str(ch);
                if cell.is_wide() {
                    wide_cells += 1;
                }
            }
        }
        text.push('\n');
    }
    Snapshot {
        name: "vt100",
        screen: text,
        alt_screen: screen.alternate_screen(),
        wide_cells,
    }
}

fn snapshot_alacritty(bytes: &[u8]) -> Snapshot {
    use alacritty_terminal::event::{Event, EventListener};
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::cell::Flags;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config, Term, TermMode};
    use alacritty_terminal::vte::ansi::Processor;

    struct NoListener;
    impl EventListener for NoListener {
        fn send_event(&self, _: Event) {}
    }
    let size = TermSize::new(COLS, ROWS);
    let mut term = Term::new(Config::default(), &size, NoListener);
    let mut processor: Processor<alacritty_terminal::vte::ansi::StdSyncHandler> = Processor::new();
    processor.advance(&mut term, bytes);

    let grid = term.grid();
    let mut text = String::new();
    let mut wide_cells = 0;
    for row in 0..grid.screen_lines() {
        for col in 0..grid.columns() {
            let cell = &grid[Point::new(Line(row as i32), Column(col))];
            text.push(if cell.c == '\0' { ' ' } else { cell.c });
            if cell.flags.contains(Flags::WIDE_CHAR) {
                wide_cells += 1;
            }
        }
        text.push('\n');
    }
    Snapshot {
        name: "alacritty_terminal",
        screen: text,
        alt_screen: term.mode().contains(TermMode::ALT_SCREEN),
        wide_cells,
    }
}

fn both(bytes: &[u8]) -> (Snapshot, Snapshot) {
    (snapshot_vt100(bytes), snapshot_alacritty(bytes))
}

fn trimmed(screen: &str) -> String {
    screen
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

/// Bytes up to, not including, the last "leave alternate screen" sequence. This
/// is the moment a full-screen program is still showing its screen.
fn before_leaving_alt_screen(bytes: &[u8]) -> &[u8] {
    const LEAVE: &[u8] = b"[?1049l";
    let at = bytes
        .windows(LEAVE.len())
        .rposition(|w| w == LEAVE)
        .expect("fixture never leaves the alternate screen");
    &bytes[..at]
}

#[test]
fn full_screen_programs_are_seen_on_the_alternate_screen() {
    for name in ["vim_open_exit.bin", "htop_one_screen.bin"] {
        let raw = load(name);
        let (v, a) = both(before_leaving_alt_screen(&raw));

        assert!(v.alt_screen, "vt100 missed the alt screen for {name}");
        assert!(a.alt_screen, "alacritty missed the alt screen for {name}");
    }
}

#[test]
fn full_screen_programs_end_back_on_the_normal_screen() {
    for name in ["vim_open_exit.bin", "htop_one_screen.bin"] {
        let (v, a) = both(&load(name));

        assert!(!v.alt_screen, "vt100 stuck in alt screen after {name}");
        assert!(!a.alt_screen, "alacritty stuck in alt screen after {name}");
    }
}

#[test]
fn htop_screen_has_its_header_and_footer_in_both_libraries() {
    // htop clears the bottom line itself (ESC[24d ESC[J) just before it exits,
    // so take the snapshot before that cleanup to see the full screen.
    let raw = load("htop_one_screen.bin");
    let shown = before_leaving_alt_screen(&raw);
    let cleanup = b"[24d[J";
    let at = shown
        .windows(cleanup.len())
        .rposition(|w| w == cleanup)
        .unwrap_or(shown.len());
    let (v, a) = both(&shown[..at]);

    for s in [&v, &a] {
        assert!(s.screen.contains("Tasks:"), "{} lost the header", s.name);
        assert!(s.screen.contains("Quit"), "{} lost the footer", s.name);
    }
}

#[test]
fn vim_screen_shows_the_edited_text_in_both_libraries() {
    let raw = load("vim_open_exit.bin");
    let (v, a) = both(before_leaving_alt_screen(&raw));

    for s in [&v, &a] {
        assert!(s.screen.contains("hello"), "{} lost the typed text", s.name);
    }
}

#[test]
fn progress_bar_cr_leaves_the_final_line_only() {
    let (v, a) = both(&load("progress_bar_cr.bin"));

    for s in [&v, &a] {
        let first = s.screen.lines().next().unwrap_or("");
        assert!(first.contains("100%"), "{} first line: {:?}", s.name, first);
        assert!(
            !first.contains(" 20%") && !first.contains(" 40%"),
            "{} kept earlier bars: {:?}",
            s.name,
            first
        );
    }
}

#[test]
fn cjk_text_takes_two_columns_per_char_in_both_libraries() {
    let (v, a) = both(&load("cjk_wide.bin"));

    // Eighteen wide characters in the fixture: 8 + 4 + 2 + ... counted by the
    // libraries themselves, so the number is the same for both.
    assert_eq!(
        v.wide_cells, a.wide_cells,
        "libraries disagree on wide cells"
    );
    assert!(v.wide_cells >= 10, "wide cells {}", v.wide_cells);
    // A wide cell is followed by an empty continuation cell, which the
    // snapshot renders as a space, so compare without spaces.
    let squeeze = |s: &str| s.replace(' ', "");
    assert!(
        squeeze(&v.screen).contains("设备名称"),
        "vt100: {}",
        trimmed(&v.screen)
    );
    assert!(
        squeeze(&a.screen).contains("设备名称"),
        "alacritty: {}",
        trimmed(&a.screen)
    );
}

/// Side by side summary, shown with `--nocapture`, for the ADR.
#[test]
fn report() {
    for name in [
        "vim_open_exit.bin",
        "htop_one_screen.bin",
        "progress_bar_cr.bin",
        "cjk_wide.bin",
    ] {
        let (v, a) = both(&load(name));
        let agree = trimmed(&v.screen) == trimmed(&a.screen);
        println!(
            "{name:22} vt100 wide={:<3} alt={:<5} | alacritty wide={:<3} alt={:<5} | same screen={agree}",
            v.wide_cells, v.alt_screen, a.wide_cells, a.alt_screen
        );
    }
}

#[test]
fn vt100_reports_the_cursor_row_and_survives_a_resize() {
    // T18 needs the cursor row for the prompt line and resize to follow the UI.
    let raw = load("htop_one_screen.bin");
    let rows = std::num::NonZeroU16::new(ROWS as u16).unwrap();
    let cols = std::num::NonZeroU16::new(COLS as u16).unwrap();
    let mut parser = vt100::Parser::new(rows, cols, 100);
    parser.process(before_leaving_alt_screen(&raw));
    let (row, col) = parser.screen().cursor_position();
    assert!(
        usize::from(row) < ROWS && usize::from(col) < COLS,
        "cursor {row},{col}"
    );

    parser.screen_mut().set_size(
        std::num::NonZeroU16::new(30).unwrap(),
        std::num::NonZeroU16::new(100).unwrap(),
    );
    let (rows, cols) = parser.screen().size();
    assert_eq!((rows.get(), cols.get()), (30, 100));
}

#[test]
fn vt100_keeps_scrollback_lines_that_scroll_off_the_top() {
    let rows = std::num::NonZeroU16::new(5).unwrap();
    let cols = std::num::NonZeroU16::new(20).unwrap();
    let mut parser = vt100::Parser::new(rows, cols, 50);
    for i in 0..20 {
        parser.process(format!("line {i}\r\n").as_bytes());
    }

    assert!(
        parser.screen().scrollback_len() >= 15,
        "len {}",
        parser.screen().scrollback_len()
    );
}
