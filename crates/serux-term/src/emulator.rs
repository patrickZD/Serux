//! The `vt100`-backed implementation of `Emulator`. This is the only file that
//! names the emulation library (ADR-0009).

use std::num::NonZeroU16;

use crate::screen::{Emulator, ScreenSnapshot, SizeError};

struct Vt100Emulator {
    parser: vt100::Parser,
}

fn non_zero(rows: u16, cols: u16) -> Result<(NonZeroU16, NonZeroU16), SizeError> {
    match (NonZeroU16::new(rows), NonZeroU16::new(cols)) {
        (Some(r), Some(c)) => Ok((r, c)),
        _ => Err(SizeError::Zero),
    }
}

pub(crate) fn build(
    rows: u16,
    cols: u16,
    scrollback: usize,
) -> Result<Box<dyn Emulator>, SizeError> {
    let (rows, cols) = non_zero(rows, cols)?;
    Ok(Box::new(Vt100Emulator {
        parser: vt100::Parser::new(rows, cols, scrollback),
    }))
}

impl Emulator for Vt100Emulator {
    fn process(&mut self, bytes: &[u8]) {
        self.parser.process(bytes);
    }

    fn snapshot(&self) -> ScreenSnapshot {
        let screen = self.parser.screen();
        let (rows, cols) = screen.size();
        let mut lines = Vec::with_capacity(usize::from(rows.get()));
        for row in 0..rows.get() {
            let mut line = String::new();
            for col in 0..cols.get() {
                // The second half of a wide character has no text of its own,
                // so it adds nothing and the character is not followed by a gap.
                let Some(cell) = screen.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = cell.contents();
                if text.is_empty() {
                    line.push(' ');
                } else {
                    line.push_str(text);
                }
            }
            line.truncate(line.trim_end().len());
            lines.push(line);
        }
        ScreenSnapshot {
            lines,
            cursor: screen.cursor_position(),
            alt_screen: screen.alternate_screen(),
            rows: rows.get(),
            cols: cols.get(),
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<(), SizeError> {
        let (rows, cols) = non_zero(rows, cols)?;
        self.parser.screen_mut().set_size(rows, cols);
        Ok(())
    }
}
