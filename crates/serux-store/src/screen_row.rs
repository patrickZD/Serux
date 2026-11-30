//! One terminal row drawn from the bytes a device sent for it (DESIGN.md 4.14.7,
//! "屏幕行"). Only what moves the cursor or erases within one row is followed:
//! `\r`, backspace, tab, and the sequences `K`, `C`, `D`, `P`, `@`. Everything
//! else draws nothing, so the drawn row can be compared with a selected row.

/// The most columns a drawn row has. Moves and inserts stop there and text past
/// it is not drawn, so a bad sequence cannot make a row grow without end.
pub const MAX_COLUMNS: usize = 65_536;
/// Columns between tab stops, as xterm.js sets them.
const TAB: usize = 8;
const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// Code points two columns wide: the ranges of Markus Kuhn's `wcwidth`, which
/// xterm.js follows for East Asian wide and full-width characters.
const WIDE: [(u32, u32); 14] = [
    (0x1100, 0x115F),
    (0x2329, 0x232A),
    (0x2E80, 0x303E),
    (0x3040, 0xA4CF),
    (0xAC00, 0xD7A3),
    (0xF900, 0xFAFF),
    (0xFE10, 0xFE19),
    (0xFE30, 0xFE6F),
    (0xFF00, 0xFF60),
    (0xFFE0, 0xFFE6),
    (0x1F300, 0x1F64F),
    (0x1F900, 0x1F9FF),
    (0x20000, 0x2FFFD),
    (0x30000, 0x3FFFD),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cell {
    Blank,
    Char(char),
    /// The right half of the wide character in the cell before.
    Tail,
}

/// The row being drawn and the cursor's column.
#[derive(Default)]
struct Row {
    cells: Vec<Cell>,
    col: usize,
}

/// The row `bytes` draw, without the blanks at its end. Bytes that are not
/// UTF-8 are drawn as `\xNN`, as the record writes them.
pub fn render(bytes: &[u8]) -> String {
    let mut row = Row::default();
    let mut at = 0;
    while at < bytes.len() {
        at = row.step(bytes, at);
    }
    row.text()
}

fn width(c: char) -> usize {
    let code = u32::from(c);
    if WIDE.iter().any(|(lo, hi)| (*lo..=*hi).contains(&code)) {
        2
    } else {
        1
    }
}

/// The UTF-8 character at the start of `bytes` and its length, if there is one.
fn utf8_char(bytes: &[u8]) -> Option<(char, usize)> {
    let len = match bytes.first()? {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => return None,
    };
    let c = std::str::from_utf8(bytes.get(..len)?)
        .ok()?
        .chars()
        .next()?;
    Some((c, len))
}

/// The first parameter of a control sequence, held to `MAX_COLUMNS`. `None`
/// when it is empty or is not a plain number.
fn first_number(params: &[u8]) -> Option<usize> {
    let field = params.split(|b| *b == b';').next()?;
    if field.is_empty() {
        return None;
    }
    let mut n: usize = 0;
    for b in field {
        if !b.is_ascii_digit() {
            return None;
        }
        n = (n * 10 + usize::from(b - b'0')).min(MAX_COLUMNS);
    }
    Some(n)
}

/// A count parameter: missing or 0 means 1, as in ECMA-48.
fn count(n: Option<usize>) -> usize {
    n.unwrap_or(1).max(1)
}

/// Where an OSC, DCS or similar string that starts at `from` ends: after a BEL
/// or `ESC \`. Another ESC ends it unfinished and starts the next sequence.
fn string_end(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while let Some(b) = bytes.get(at) {
        match *b {
            BEL => return at + 1,
            ESC if bytes.get(at + 1) == Some(&b'\\') => return at + 2,
            ESC => return at,
            _ => at += 1,
        }
    }
    bytes.len()
}

/// Where an escape sequence that is neither CSI nor a string ends: intermediate
/// bytes, then one final byte. `from` is the byte after the ESC.
fn other_end(bytes: &[u8], from: usize) -> usize {
    let mut at = from;
    while let Some(b) = bytes.get(at) {
        match *b {
            0x20..=0x2F => at += 1,
            0x30..=0x7E => return at + 1,
            _ => return at,
        }
    }
    bytes.len()
}

impl Row {
    /// Draw what starts at `at` and return where the next thing starts.
    fn step(&mut self, bytes: &[u8], at: usize) -> usize {
        let Some(&b) = bytes.get(at) else {
            return bytes.len();
        };
        match b {
            ESC => return self.escape(bytes, at),
            b'\r' => self.col = 0,
            0x08 => self.col = self.col.saturating_sub(1),
            b'\t' => self.col = ((self.col / TAB + 1) * TAB).min(MAX_COLUMNS),
            0x20..=0x7E => self.put(char::from(b)),
            // Bell and the other C0 controls, and DEL, draw nothing.
            0x00..=0x1F | 0x7F => {}
            _ => return self.utf8(bytes, at),
        }
        at + 1
    }

    /// A character that is not ASCII. A C1 control draws nothing; a byte that
    /// does not start a UTF-8 character is drawn as `\xNN`.
    fn utf8(&mut self, bytes: &[u8], at: usize) -> usize {
        let rest = bytes.get(at..).unwrap_or_default();
        match utf8_char(rest) {
            Some((c, len)) => {
                if !('\u{80}'..='\u{9f}').contains(&c) {
                    self.put(c);
                }
                at + len
            }
            None => {
                let byte = rest.first().copied().unwrap_or_default();
                format!("\\x{byte:02X}").chars().for_each(|c| self.put(c));
                at + 1
            }
        }
    }

    /// The escape sequence at `at`: followed when it moves or erases in the
    /// row, skipped otherwise. Returns where the next thing starts.
    fn escape(&mut self, bytes: &[u8], at: usize) -> usize {
        match bytes.get(at + 1) {
            Some(b'[') => self.csi(bytes, at + 2),
            Some(b']' | b'P' | b'X' | b'^' | b'_') => string_end(bytes, at + 2),
            Some(_) => other_end(bytes, at + 1),
            None => bytes.len(),
        }
    }

    /// A control sequence whose parameters start at `from`. A byte that cannot
    /// be in one ends it unfinished and is drawn as usual.
    fn csi(&mut self, bytes: &[u8], from: usize) -> usize {
        let mut end = from;
        while let Some(&b) = bytes.get(end) {
            match b {
                0x20..=0x3F => end += 1,
                0x40..=0x7E => {
                    self.control(bytes.get(from..end).unwrap_or_default(), b);
                    return end + 1;
                }
                _ => return end,
            }
        }
        bytes.len()
    }

    /// Follow `CSI <params> <last>` when it moves the cursor or erases in the row.
    fn control(&mut self, params: &[u8], last: u8) {
        // A private sequence (`\x1B[?2004h`) or one with an intermediate byte
        // is a mode or a style, never a move within the row.
        let private = params.first().is_some_and(|b| (0x3C..=0x3F).contains(b));
        if private || params.iter().any(|b| (0x20..=0x2F).contains(b)) {
            return;
        }
        let n = first_number(params);
        match last {
            b'K' => self.erase(n.unwrap_or(0)),
            b'C' => self.col = (self.col + count(n)).min(MAX_COLUMNS),
            b'D' => self.col = self.col.saturating_sub(count(n)),
            b'P' => self.delete(count(n)),
            b'@' => self.insert(count(n)),
            _ => {}
        }
    }

    /// Write `c` at the cursor and move past it. Nothing is written past `MAX_COLUMNS`.
    fn put(&mut self, c: char) {
        let w = width(c);
        if self.col + w > MAX_COLUMNS {
            return;
        }
        self.split_wide(self.col);
        self.split_wide(self.col + w - 1);
        if self.cells.len() < self.col + w {
            self.cells.resize(self.col + w, Cell::Blank);
        }
        self.cells[self.col] = Cell::Char(c);
        if w == 2 {
            self.cells[self.col + 1] = Cell::Tail;
        }
        self.col += w;
    }

    /// When the cell at `at` is half of a wide character, blank both halves.
    fn split_wide(&mut self, at: usize) {
        let (head, tail) = match self.cells.get(at) {
            Some(Cell::Tail) => (at.saturating_sub(1), at),
            Some(Cell::Char(c)) if width(*c) == 2 => (at, at + 1),
            _ => return,
        };
        for i in [head, tail] {
            if let Some(cell) = self.cells.get_mut(i) {
                *cell = Cell::Blank;
            }
        }
    }

    /// `CSI K`: 0 erases from the cursor to the end, 1 from the start to the
    /// cursor, 2 the whole row.
    fn erase(&mut self, mode: usize) {
        match mode {
            0 => {
                self.split_wide(self.col);
                self.cells.truncate(self.col);
            }
            1 => {
                self.split_wide(self.col);
                let end = (self.col + 1).min(self.cells.len());
                self.cells[..end].fill(Cell::Blank);
            }
            2 => self.cells.clear(),
            _ => {}
        }
    }

    /// `CSI P`: remove `n` cells at the cursor; the rest of the row moves left.
    fn delete(&mut self, n: usize) {
        if self.col >= self.cells.len() {
            return;
        }
        let end = (self.col + n).min(self.cells.len());
        self.split_wide(self.col);
        if self.cells.get(end) == Some(&Cell::Tail) {
            self.split_wide(end);
        }
        self.cells.drain(self.col..end);
    }

    /// `CSI @`: put `n` blanks at the cursor; the rest of the row moves right.
    fn insert(&mut self, n: usize) {
        if self.col >= self.cells.len() {
            return;
        }
        if self.cells.get(self.col) == Some(&Cell::Tail) {
            self.split_wide(self.col);
        }
        let blanks = std::iter::repeat_n(Cell::Blank, n.min(MAX_COLUMNS));
        self.cells.splice(self.col..self.col, blanks);
        self.cells.truncate(MAX_COLUMNS);
    }

    fn text(&self) -> String {
        let mut out: String = self
            .cells
            .iter()
            .filter_map(|cell| match cell {
                Cell::Char(c) => Some(*c),
                Cell::Blank => Some(' '),
                Cell::Tail => None,
            })
            .collect();
        out.truncate(out.trim_end().len());
        out
    }
}

#[cfg(test)]
#[path = "screen_row_tests.rs"]
mod tests;
