//! The session record read as the rows the terminal showed (DESIGN.md 4.14.7,
//! "屏幕行").
//!
//! Record lines are cut wherever the direction changes, so a command typed key
//! by key is dozens of lines: the prompt, each key sent, each echo. This joins
//! the received pieces of one row again, steps over the sent lines between
//! them, and draws the row as a terminal does (`screen_row`). Each row keeps
//! the record line it starts at and how many record lines it covers, so a card
//! made from it still names real record lines. It only reads.

use std::io::BufRead;

use serux_types::frame::Direction;
use time::OffsetDateTime;

use crate::export_log::{read_raw_lines, LineEnd, RawLine, TextLine};
use crate::screen_row::render;
use crate::StoreError;

/// Most bytes one row gathers, sent lines inside it included. A row that
/// reaches it ends there, so a full-screen program that sends no line feed for
/// a long time does not turn the rest of the record into one row.
pub const MAX_ROW_BYTES: usize = 64 * 1024;

/// One row of the screen view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenLine {
    /// The record line the row starts at, numbered as `search_log` numbers them.
    pub first: u64,
    /// Record lines the row covers, sent lines between its pieces included.
    pub count: u64,
    /// Time and direction of the first record line. A received row's text is
    /// drawn by `screen_row::render`; any other line keeps the record's text.
    pub line: TextLine,
}

/// The received row being gathered.
struct Open {
    first: u64,
    /// The record line of its last received piece.
    last: u64,
    at: OffsetDateTime,
    bytes: Vec<u8>,
    /// Bytes gathered so far, sent lines held after it included.
    size: usize,
}

/// Joins record lines into rows and hands each row to `sink`.
struct Rows<F> {
    sink: F,
    open: Option<Open>,
    /// Sent lines after the open row's last piece. They are inside the row if
    /// another received piece follows, else each one stands on its own.
    held: Vec<(u64, TextLine)>,
    stopped: bool,
}

impl<F: FnMut(ScreenLine) -> Result<bool, StoreError>> Rows<F> {
    fn give(&mut self, first: u64, count: u64, line: TextLine) -> Result<(), StoreError> {
        if !self.stopped && !(self.sink)(ScreenLine { first, count, line })? {
            self.stopped = true;
        }
        Ok(())
    }

    /// Record line `n`.
    fn line(&mut self, n: u64, raw: RawLine) -> Result<(), StoreError> {
        match raw {
            RawLine {
                dir: Direction::Rx,
                bytes: Some(bytes),
                at,
                end,
            } => self.piece(n, at, bytes, end),
            other => self.other(n, other.into_text()),
        }
    }

    /// A received piece: it starts a row or goes on with the open one. Only a
    /// piece cut short by the other side or a credential frame leaves it open.
    fn piece(
        &mut self,
        n: u64,
        at: OffsetDateTime,
        bytes: Vec<u8>,
        end: LineEnd,
    ) -> Result<(), StoreError> {
        let open = self.open.get_or_insert_with(|| Open {
            first: n,
            last: n,
            at,
            bytes: Vec::new(),
            size: 0,
        });
        open.size += bytes.len();
        open.bytes.extend_from_slice(&bytes);
        open.last = n;
        let full = open.size >= MAX_ROW_BYTES;
        // The sent lines held so far lie between two pieces: inside the row.
        self.held.clear();
        if end == LineEnd::Cut && !full {
            Ok(())
        } else {
            self.close()
        }
    }

    /// A sent line, or a received credential line.
    fn other(&mut self, n: u64, line: TextLine) -> Result<(), StoreError> {
        if line.dir == Direction::Tx {
            if let Some(open) = self.open.as_mut() {
                open.size += line.text.len();
                let full = open.size >= MAX_ROW_BYTES;
                self.held.push((n, line));
                return if full { self.close() } else { Ok(()) };
            }
        }
        self.close()?;
        self.give(n, 1, line)
    }

    /// End the open row and give it out, then each sent line held after it.
    fn close(&mut self) -> Result<(), StoreError> {
        if let Some(open) = self.open.take() {
            let line = TextLine {
                at: open.at,
                dir: Direction::Rx,
                text: render(&open.bytes),
            };
            self.give(open.first, open.last - open.first + 1, line)?;
        }
        for (n, line) in std::mem::take(&mut self.held) {
            self.give(n, 1, line)?;
        }
        Ok(())
    }
}

/// Read the record in `source` as rows and give each to `sink`, in order,
/// until the end or until `sink` returns `false`. Only record lines `from..to`
/// are looked at: earlier lines are skipped, and a row still open at `to` ends
/// there. Starting at the first line of a row gives the rows a read from line
/// 0 gives from there on.
pub fn read_screen_lines<R: BufRead, F: FnMut(ScreenLine) -> Result<bool, StoreError>>(
    source: R,
    from: u64,
    to: u64,
    sink: F,
) -> Result<(), StoreError> {
    let mut rows = Rows {
        sink,
        open: None,
        held: Vec::new(),
        stopped: false,
    };
    let mut number = 0u64;
    read_raw_lines(source, |raw| {
        let n = number;
        number += 1;
        if n >= to {
            return Ok(false);
        }
        if n >= from {
            rows.line(n, raw)?;
        }
        Ok(!rows.stopped)
    })?;
    rows.close()
}

/// At most `max` rows of the record lines `from..to`: a window to show, or the
/// lines of a reference card.
pub fn screen_window<R: BufRead>(
    source: R,
    from: u64,
    to: u64,
    max: usize,
) -> Result<Vec<ScreenLine>, StoreError> {
    let mut out = Vec::new();
    if max == 0 {
        return Ok(out);
    }
    read_screen_lines(source, from, to, |row| {
        out.push(row);
        Ok(out.len() < max)
    })?;
    Ok(out)
}

#[cfg(test)]
#[path = "screen_log_tests.rs"]
mod tests;
