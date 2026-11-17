//! Remove terminal control sequences from a byte stream (DESIGN.md 4.5).
//!
//! A small state machine, not a full emulator: it only has to find where the
//! escape sequences are, so the line log can show readable text. Screen
//! contents come from the `vt100` model instead.

/// What `strip` found in one call, so a caller can carry an unfinished
/// sequence over to the next chunk.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stripper {
    state: State,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// Saw ESC, waiting for the byte that says what kind of sequence follows.
    Esc,
    /// Inside `ESC [ ...`, ends at a byte in 0x40..=0x7e.
    Csi,
    /// Inside `ESC ] ...`, ends at BEL or `ESC \`.
    Osc,
    /// Saw ESC inside an OSC, waiting for `\`.
    OscEsc,
    /// `ESC (`, `ESC )` and similar: one more byte to swallow.
    Charset,
}

impl Stripper {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return `input` without control sequences. Carriage returns, line feeds,
    /// tabs and backspaces are kept, because the line log needs them. State is
    /// kept between calls, so a sequence cut across two chunks is still removed.
    pub fn strip(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len());
        for &b in input {
            self.state = match self.state {
                State::Text => {
                    if b == 0x1b {
                        State::Esc
                    } else {
                        out.push(b);
                        State::Text
                    }
                }
                State::Esc => match b {
                    b'[' => State::Csi,
                    b']' => State::Osc,
                    // Charset selection takes one more byte: ESC ( B, ESC ) 0.
                    b'(' | b')' | b'*' | b'+' | b'#' | b'%' => State::Charset,
                    // A second ESC restarts the sequence.
                    0x1b => State::Esc,
                    // Any other single byte ends a two-byte escape: ESC =, ESC >, ESC M.
                    _ => State::Text,
                },
                State::Csi => {
                    // Parameter and intermediate bytes are 0x20..=0x3f, the final
                    // byte is 0x40..=0x7e. A control byte or ESC aborts the sequence.
                    if (0x40..=0x7e).contains(&b) {
                        State::Text
                    } else if b == 0x1b {
                        State::Esc
                    } else {
                        State::Csi
                    }
                }
                State::Osc => match b {
                    0x07 => State::Text,
                    0x1b => State::OscEsc,
                    _ => State::Osc,
                },
                State::OscEsc => {
                    if b == b'\\' {
                        State::Text
                    } else {
                        State::Osc
                    }
                }
                State::Charset => State::Text,
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(input: &[u8]) -> Vec<u8> {
        Stripper::new().strip(input)
    }

    #[test]
    fn plain_text_passes_through_unchanged() {
        assert_eq!(strip(b"hello world\r\n"), b"hello world\r\n");
        assert_eq!(strip("中文 ok".as_bytes()), "中文 ok".as_bytes());
        assert_eq!(strip(b""), b"");
    }

    #[test]
    fn colour_and_cursor_sequences_are_removed() {
        assert_eq!(strip(b"\x1b[31mred\x1b[0m text"), b"red text");
        assert_eq!(strip(b"\x1b[1;32;40mok\x1b[m"), b"ok");
        assert_eq!(strip(b"a\x1b[2Kb\x1b[10;20Hc"), b"abc");
        assert_eq!(strip(b"\x1b[?25l\x1b[?1049hx\x1b[?1049l"), b"x");
    }

    #[test]
    fn osc_title_sequences_end_at_bel_or_string_terminator() {
        assert_eq!(strip(b"\x1b]0;my title\x07after"), b"after");
        assert_eq!(strip(b"\x1b]2;title\x1b\\after"), b"after");
    }

    #[test]
    fn charset_and_keypad_escapes_are_removed() {
        assert_eq!(strip(b"\x1b(Bx\x1b)0y"), b"xy");
        assert_eq!(strip(b"\x1b=a\x1b>b"), b"ab");
    }

    #[test]
    fn line_breaks_tabs_and_backspaces_survive() {
        assert_eq!(strip(b"a\tb\x08c\r\nd"), b"a\tb\x08c\r\nd");
    }

    #[test]
    fn a_sequence_split_across_chunks_is_still_removed() {
        let mut s = Stripper::new();
        let mut out = s.strip(b"ab\x1b[3");
        out.extend(s.strip(b"1mcd\x1b"));
        out.extend(s.strip(b"[0mef"));

        assert_eq!(out, b"abcdef");
    }

    #[test]
    fn an_osc_split_across_chunks_is_still_removed() {
        let mut s = Stripper::new();
        let mut out = s.strip(b"x\x1b]0;ti");
        out.extend(s.strip(b"tle\x07y"));

        assert_eq!(out, b"xy");
    }

    #[test]
    fn a_lone_trailing_escape_does_not_eat_the_next_text() {
        let mut s = Stripper::new();
        let mut out = s.strip(b"a\x1b");
        out.extend(s.strip(b"[mb"));

        assert_eq!(out, b"ab");
    }

    #[test]
    fn utf8_text_next_to_sequences_is_not_damaged() {
        assert_eq!(
            strip("\x1b[1m设备\x1b[0m名称".as_bytes()),
            "设备名称".as_bytes()
        );
    }

    #[test]
    fn an_unterminated_sequence_swallows_only_to_the_end() {
        assert_eq!(strip(b"keep\x1b[12;3"), b"keep");
    }

    #[test]
    fn every_byte_value_is_handled_without_panicking() {
        let mut s = Stripper::new();
        let all: Vec<u8> = (0..=255).collect();
        let _ = s.strip(&all);
        let _ = s.strip(&all);
    }
}
