//! Display transform for received bytes (F-SER-04, RL-16, T27).
//!
//! Sits between the byte batcher and the terminal on the display path only. The
//! stored record is never read or changed here: `apply` takes a shared slice and
//! returns new bytes. Text mode turns a legacy charset (GBK) into UTF-8, which
//! is all xterm.js reads. Hex mode shows a hex dump instead of the text.
//!
//! A decoder keeps its state between calls, so a character split across two
//! chunks is shown once, whole.

use crate::line_log::Charset;

/// How received bytes are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Text(Charset),
    Hex,
}

/// Bytes per hex dump row.
pub const HEX_ROW: usize = 16;

pub struct DisplayFilter {
    view: View,
    gbk: Option<encoding_rs::Decoder>,
    /// Raw bytes already shown in hex mode, so offsets keep counting.
    hex_offset: u64,
}

impl DisplayFilter {
    pub fn new(view: View) -> Self {
        let mut f = Self {
            view,
            gbk: None,
            hex_offset: 0,
        };
        f.set_view(view);
        f
    }

    /// Switch the view. A character that was cut in half is dropped, and hex
    /// offsets start again from zero.
    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.hex_offset = 0;
        // A fresh decoder drops any half character left from the old view.
        self.gbk = match view {
            View::Text(Charset::Gbk) => Some(encoding_rs::GBK.new_decoder_without_bom_handling()),
            _ => None,
        };
    }

    pub fn view(&self) -> View {
        self.view
    }

    /// The display bytes (UTF-8) for the next received chunk.
    pub fn apply(&mut self, bytes: &[u8]) -> Vec<u8> {
        match (self.view, self.gbk.as_mut()) {
            // xterm.js reads UTF-8 itself and shows its own replacement for bad bytes.
            (View::Text(Charset::Utf8), _) => bytes.to_vec(),
            (View::Text(Charset::Gbk), Some(decoder)) => decode_gbk(decoder, bytes),
            (View::Text(Charset::Gbk), None) => bytes.to_vec(),
            (View::Hex, _) => {
                let rows = hex_rows(self.hex_offset, bytes);
                self.hex_offset += bytes.len() as u64;
                rows
            }
        }
    }
}

fn decode_gbk(decoder: &mut encoding_rs::Decoder, bytes: &[u8]) -> Vec<u8> {
    // Worst case with replacement, so the whole chunk always fits in one call.
    let room = decoder
        .max_utf8_buffer_length(bytes.len())
        .unwrap_or_else(|| bytes.len().saturating_mul(3).saturating_add(16));
    let mut out = String::with_capacity(room);
    // `last = false`: a character cut at the end of the chunk waits for the next one.
    let _ = decoder.decode_to_string(bytes, &mut out, false);
    out.into_bytes()
}

/// Rows of `offset  hex bytes  |text|`, up to `HEX_ROW` bytes each. Every row is
/// padded to the same width, so the text column lines up.
fn hex_rows(start: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = String::new();
    for (n, row) in bytes.chunks(HEX_ROW).enumerate() {
        let offset = start + (n * HEX_ROW) as u64;
        out.push_str(&format!("{offset:08X}  "));
        for i in 0..HEX_ROW {
            match row.get(i) {
                Some(b) => out.push_str(&format!("{b:02X} ")),
                None => out.push_str("   "),
            }
        }
        out.push_str(" |");
        // Only printable ASCII is shown as text. Anything else, including ESC,
        // is a dot, so a dump can never inject control sequences into the screen.
        out.extend(row.iter().map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        }));
        out.push_str("|\r\n");
    }
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(bytes: &[u8]) -> String {
        String::from_utf8(bytes.to_vec()).expect("the filter emits UTF-8")
    }

    /// "中文" in GBK.
    const GBK_ZHONGWEN: [u8; 4] = [0xD6, 0xD0, 0xCE, 0xC4];

    #[test]
    fn utf8_text_view_passes_the_bytes_through_unchanged() {
        let mut f = DisplayFilter::new(View::Text(Charset::Utf8));
        let input = "ok \u{4e2d}\u{6587}\x1b[31m\r\n".as_bytes();

        assert_eq!(f.apply(input), input);
    }

    #[test]
    fn utf8_text_view_does_not_repair_bad_bytes() {
        // xterm.js shows its own replacement. Rewriting here would hide the fault.
        let mut f = DisplayFilter::new(View::Text(Charset::Utf8));

        assert_eq!(f.apply(&[0xD6, 0xD0]), [0xD6, 0xD0]);
    }

    #[test]
    fn the_same_bytes_read_differently_in_utf8_and_gbk() {
        let mut utf8 = DisplayFilter::new(View::Text(Charset::Utf8));
        let mut gbk = DisplayFilter::new(View::Text(Charset::Gbk));

        let as_utf8 = utf8.apply(&GBK_ZHONGWEN);
        let as_gbk = gbk.apply(&GBK_ZHONGWEN);

        assert_eq!(text(&as_gbk), "\u{4e2d}\u{6587}");
        assert_ne!(as_utf8, as_gbk);
    }

    #[test]
    fn the_input_bytes_are_not_changed_by_either_view() {
        let original = GBK_ZHONGWEN.to_vec();
        let mut bytes = original.clone();

        for view in [
            View::Text(Charset::Utf8),
            View::Text(Charset::Gbk),
            View::Hex,
        ] {
            let _ = DisplayFilter::new(view).apply(&bytes);
            assert_eq!(bytes, original, "{view:?}");
        }
        bytes.clear();
    }

    #[test]
    fn a_gbk_character_split_across_chunks_is_shown_once_and_whole() {
        let mut f = DisplayFilter::new(View::Text(Charset::Gbk));

        let first = f.apply(&GBK_ZHONGWEN[..1]);
        let second = f.apply(&GBK_ZHONGWEN[1..3]);
        let third = f.apply(&GBK_ZHONGWEN[3..]);

        assert_eq!(text(&first), "");
        assert_eq!(
            format!("{}{}{}", text(&first), text(&second), text(&third)),
            "\u{4e2d}\u{6587}"
        );
    }

    #[test]
    fn gbk_keeps_ascii_and_control_bytes_so_terminal_sequences_still_work() {
        let mut f = DisplayFilter::new(View::Text(Charset::Gbk));
        let mut input = b"\x1b[1mhi\x1b[0m\r\n".to_vec();
        input.extend_from_slice(&GBK_ZHONGWEN);

        assert_eq!(
            text(&f.apply(&input)),
            "\x1b[1mhi\x1b[0m\r\n\u{4e2d}\u{6587}"
        );
    }

    #[test]
    fn gbk_bytes_that_are_not_valid_become_the_replacement_character() {
        let mut f = DisplayFilter::new(View::Text(Charset::Gbk));

        let out = text(&f.apply(&[0xFF, b'a']));

        assert!(out.contains('\u{FFFD}') && out.ends_with('a'), "{out:?}");
    }

    #[test]
    fn empty_input_gives_empty_output_in_every_view() {
        for view in [
            View::Text(Charset::Utf8),
            View::Text(Charset::Gbk),
            View::Hex,
        ] {
            assert!(DisplayFilter::new(view).apply(&[]).is_empty(), "{view:?}");
        }
    }

    #[test]
    fn hex_shows_offset_bytes_and_text_in_columns() {
        let mut f = DisplayFilter::new(View::Hex);

        let out = text(&f.apply(b"Hi\n"));

        assert_eq!(
            out,
            format!(
                "00000000  48 69 0A{}  |Hi.|\r\n",
                " ".repeat(3 * (HEX_ROW - 3))
            )
        );
    }

    #[test]
    fn hex_rows_hold_sixteen_bytes_and_the_next_row_has_the_next_offset() {
        let mut f = DisplayFilter::new(View::Hex);
        let input: Vec<u8> = (0u8..20).collect();

        let out = text(&f.apply(&input));
        let rows: Vec<&str> = out.split("\r\n").filter(|r| !r.is_empty()).collect();

        assert_eq!(rows.len(), 2);
        assert!(rows[0].starts_with("00000000  00 01 02"));
        assert!(rows[1].starts_with("00000010  10 11 12 13"));
    }

    #[test]
    fn hex_offsets_keep_counting_across_chunks() {
        let mut f = DisplayFilter::new(View::Hex);
        let _ = f.apply(&[0u8; 5]);

        let out = text(&f.apply(&[1u8; 3]));

        assert!(out.starts_with("00000005  01 01 01"), "{out}");
    }

    #[test]
    fn hex_shows_unprintable_bytes_as_dots_and_never_the_raw_byte() {
        let mut f = DisplayFilter::new(View::Hex);

        let out = text(&f.apply(&[0x00, 0x1B, 0x7F, 0xFF, b'A']));

        assert!(out.ends_with("|....A|\r\n"), "{out:?}");
        assert!(!out.contains('\x1b'));
    }

    #[test]
    fn every_hex_row_has_the_same_width_so_the_text_column_lines_up() {
        let mut f = DisplayFilter::new(View::Hex);
        let out = text(&f.apply(&[7u8; 21]));
        let widths: Vec<usize> = out
            .split("\r\n")
            .filter(|r| !r.is_empty())
            .map(|r| r.find('|').unwrap_or(0))
            .collect();

        assert_eq!(widths.len(), 2);
        assert_eq!(widths[0], widths[1]);
    }

    #[test]
    fn switching_views_changes_the_output_from_then_on() {
        let mut f = DisplayFilter::new(View::Text(Charset::Utf8));
        assert_eq!(f.apply(b"ab"), b"ab");

        f.set_view(View::Hex);
        assert_eq!(f.view(), View::Hex);
        assert!(text(&f.apply(b"ab")).starts_with("00000000  61 62"));

        f.set_view(View::Text(Charset::Gbk));
        assert_eq!(text(&f.apply(&GBK_ZHONGWEN)), "\u{4e2d}\u{6587}");
    }

    #[test]
    fn switching_drops_a_half_character_instead_of_gluing_it_to_new_bytes() {
        let mut f = DisplayFilter::new(View::Text(Charset::Gbk));
        let _ = f.apply(&GBK_ZHONGWEN[..1]);

        f.set_view(View::Text(Charset::Gbk));

        assert!(!text(&f.apply(&GBK_ZHONGWEN[1..2])).contains('\u{4e2d}'));
    }

    #[test]
    fn hex_offsets_start_again_after_a_switch() {
        let mut f = DisplayFilter::new(View::Hex);
        let _ = f.apply(&[0u8; 40]);

        f.set_view(View::Hex);

        assert!(text(&f.apply(&[9])).starts_with("00000000  09"));
    }
}
