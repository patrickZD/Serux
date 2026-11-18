//! Send settings for a serial session (F-SER-06, T26).
//!
//! `SendOptions::plan` is pure: it turns what the user typed or pasted into a
//! list of steps, each a few bytes and the pause after them. `send_paced` runs
//! the steps against any `ByteLink`, with the sleep injected so the pacing is
//! tested without waiting. The pacing is for boards with a tiny input buffer
//! (bootloaders, MCU consoles) that drop bytes arriving faster than they read.
//!
//! Applies to typed text and pasted text. It is not used for HEX send or for
//! credential bytes, which are written whole.
//!
//! `local_echo` is carried here because it is a send setting in the dialog. The
//! terminal session (T27, T35) reads it and shows `Step::bytes` on screen; this
//! module only reports the bytes that were actually sent.

use std::fmt;
use std::time::Duration;

use serux_types::secret::WriteBytes;

use super::error::SerialError;
use crate::link::{ByteLink, LinkError};

/// Longest delay accepted for either setting. A longer value is almost always a
/// unit mistake (seconds typed as milliseconds) and would make a paste look hung.
pub const DELAY_MAX: Duration = Duration::from_millis(5_000);

/// How long Break is held. A line break condition must outlast a character
/// time at the slowest common speed; 250 ms is the long-standing default.
pub const BREAK_HOLD: Duration = Duration::from_millis(250);

/// The line ending sent for each Enter or pasted line break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Newline {
    Cr,
    Lf,
    CrLf,
}

impl Newline {
    fn bytes(self) -> &'static [u8] {
        match self {
            Newline::Cr => b"\r",
            Newline::Lf => b"\n",
            Newline::CrLf => b"\r\n",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOptionsError {
    DelayTooLong { field: &'static str },
}

impl fmt::Display for SendOptionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SendOptionsError::DelayTooLong { field } => {
                write!(f, "{field} is longer than {} ms", DELAY_MAX.as_millis())
            }
        }
    }
}

impl std::error::Error for SendOptionsError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendOptions {
    pub newline: Newline,
    pub local_echo: bool,
    /// Pause after every character.
    pub char_delay: Duration,
    /// Pause after every line ending, on top of `char_delay`.
    pub line_delay: Duration,
}

impl Default for SendOptions {
    /// CRLF is what most embedded consoles and bootloaders accept; no echo, no pacing.
    fn default() -> Self {
        Self {
            newline: Newline::CrLf,
            local_echo: false,
            char_delay: Duration::ZERO,
            line_delay: Duration::ZERO,
        }
    }
}

/// A few bytes to write, then a pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub bytes: Vec<u8>,
    pub delay_after: Duration,
}

impl SendOptions {
    pub fn validate(&self) -> Result<(), SendOptionsError> {
        if self.char_delay > DELAY_MAX {
            return Err(SendOptionsError::DelayTooLong {
                field: "character delay",
            });
        }
        if self.line_delay > DELAY_MAX {
            return Err(SendOptionsError::DelayTooLong {
                field: "line delay",
            });
        }
        Ok(())
    }

    /// Turn `input` into steps. Every CR, LF or CRLF in the input becomes one
    /// configured line ending. With no delays the result is one step, so an
    /// unpaced send is one write.
    pub fn plan(&self, input: &[u8]) -> Vec<Step> {
        let units = split_units(input, self.newline);
        if self.char_delay.is_zero() && self.line_delay.is_zero() {
            return whole(units);
        }
        if self.char_delay.is_zero() {
            return by_line(units, self.line_delay);
        }
        units
            .into_iter()
            .map(|u| Step {
                bytes: u.bytes,
                delay_after: self.char_delay
                    + if u.line_end {
                        self.line_delay
                    } else {
                        Duration::ZERO
                    },
            })
            .collect()
    }
}

/// One character as the device sees it: a line ending, a whole UTF-8 character,
/// or a single byte that is not part of valid UTF-8 (GBK, binary).
struct Unit {
    bytes: Vec<u8>,
    line_end: bool,
}

/// Length of the UTF-8 sequence that starts with `first`, or 1 when it cannot start one.
fn utf8_width(first: u8) -> usize {
    match first {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => 1,
    }
}

fn split_units(input: &[u8], newline: Newline) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let (len, line_end) = match input[i] {
            // CRLF is one break; a lone CR or LF is one break as well.
            b'\r' if input.get(i + 1) == Some(&b'\n') => (2, true),
            b'\r' | b'\n' => (1, true),
            first => {
                let w = utf8_width(first);
                let whole_char = input
                    .get(i..i + w)
                    .is_some_and(|c| std::str::from_utf8(c).is_ok());
                (if whole_char { w } else { 1 }, false)
            }
        };
        let bytes = if line_end {
            newline.bytes().to_vec()
        } else {
            input[i..i + len].to_vec()
        };
        units.push(Unit { bytes, line_end });
        i += len;
    }
    units
}

fn whole(units: Vec<Unit>) -> Vec<Step> {
    if units.is_empty() {
        return Vec::new();
    }
    let bytes = units.into_iter().flat_map(|u| u.bytes).collect();
    vec![Step {
        bytes,
        delay_after: Duration::ZERO,
    }]
}

/// Text stays together up to and including its line ending, which carries the pause.
fn by_line(units: Vec<Unit>, line_delay: Duration) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut pending: Vec<u8> = Vec::new();
    for u in units {
        pending.extend_from_slice(&u.bytes);
        if u.line_end {
            steps.push(Step {
                bytes: std::mem::take(&mut pending),
                delay_after: line_delay,
            });
        }
    }
    if !pending.is_empty() {
        steps.push(Step {
            bytes: pending,
            delay_after: Duration::ZERO,
        });
    }
    steps
}

/// Run `steps` against `link`. `sleep` is called with each non-zero pause, in
/// order, after the bytes before it were written. Stops at the first write error.
pub fn send_paced(
    link: &dyn ByteLink,
    steps: &[Step],
    sleep: &mut dyn FnMut(Duration),
) -> Result<(), LinkError> {
    for step in steps {
        // Typed and pasted text is plain. Credentials never come through here (RL-03).
        link.write(WriteBytes::Plain(step.bytes.clone()))?;
        if !step.delay_after.is_zero() {
            sleep(step.delay_after);
        }
    }
    Ok(())
}

/// The break condition of a serial line (F-SER-08). Implemented by the open
/// port; a fake in tests records the order of calls.
pub trait BreakLine {
    fn set_break(&mut self) -> Result<(), SerialError>;
    fn clear_break(&mut self) -> Result<(), SerialError>;
}

/// Hold the line in break for `hold`, then release it. The release is tried even
/// when the wait or the start failed halfway, so a port is never left in break.
pub fn send_break(
    line: &mut dyn BreakLine,
    hold: Duration,
    sleep: &mut dyn FnMut(Duration),
) -> Result<(), SerialError> {
    line.set_break()?;
    sleep(hold);
    line.clear_break()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mem_link::{ConsoleMode, MemLink};

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn opts(newline: Newline, char_ms: u64, line_ms: u64) -> SendOptions {
        SendOptions {
            newline,
            local_echo: false,
            char_delay: MS(char_ms),
            line_delay: MS(line_ms),
        }
    }

    fn sent(steps: &[Step]) -> Vec<u8> {
        steps.iter().flat_map(|s| s.bytes.clone()).collect()
    }

    #[test]
    fn the_default_is_crlf_without_echo_or_delay() {
        let o = SendOptions::default();

        assert_eq!(o.newline, Newline::CrLf);
        assert!(!o.local_echo);
        assert_eq!(
            (o.char_delay, o.line_delay),
            (Duration::ZERO, Duration::ZERO)
        );
        assert_eq!(o.validate(), Ok(()));
    }

    #[test]
    fn every_kind_of_line_break_in_the_input_becomes_the_chosen_ending() {
        for input in [&b"a\rb"[..], b"a\nb", b"a\r\nb"] {
            for (nl, want) in [
                (Newline::Cr, &b"a\rb"[..]),
                (Newline::Lf, b"a\nb"),
                (Newline::CrLf, b"a\r\nb"),
            ] {
                let steps = opts(nl, 0, 0).plan(input);

                assert_eq!(sent(&steps), want, "{input:?} as {nl:?}");
            }
        }
    }

    #[test]
    fn a_crlf_pair_is_one_line_break_not_two() {
        let steps = opts(Newline::Lf, 0, 0).plan(b"x\r\ny\r\n");

        assert_eq!(sent(&steps), b"x\ny\n");
    }

    #[test]
    fn two_separate_breaks_stay_two() {
        let steps = opts(Newline::Lf, 0, 0).plan(b"x\r\rz\n\nw");

        assert_eq!(sent(&steps), b"x\n\nz\n\nw");
    }

    #[test]
    fn without_delays_the_whole_input_is_one_step_with_no_pause() {
        let steps = opts(Newline::CrLf, 0, 0).plan(b"help\r");

        assert_eq!(
            steps,
            vec![Step {
                bytes: b"help\r\n".to_vec(),
                delay_after: Duration::ZERO
            }]
        );
    }

    #[test]
    fn empty_input_plans_nothing() {
        assert!(SendOptions::default().plan(b"").is_empty());
    }

    #[test]
    fn a_character_delay_makes_one_step_per_character_with_that_pause() {
        let steps = opts(Newline::Cr, 5, 0).plan(b"ab\r");

        assert_eq!(
            steps,
            vec![
                Step {
                    bytes: b"a".to_vec(),
                    delay_after: MS(5)
                },
                Step {
                    bytes: b"b".to_vec(),
                    delay_after: MS(5)
                },
                Step {
                    bytes: b"\r".to_vec(),
                    delay_after: MS(5)
                },
            ]
        );
    }

    #[test]
    fn a_two_byte_line_ending_is_one_character_for_pacing() {
        let steps = opts(Newline::CrLf, 5, 0).plan(b"a\r");

        assert_eq!(steps.len(), 2);
        assert_eq!(steps[1].bytes, b"\r\n");
    }

    #[test]
    fn the_line_delay_is_added_after_each_line_ending_only() {
        let steps = opts(Newline::Lf, 2, 30).plan(b"a\nb");

        let pauses: Vec<Duration> = steps.iter().map(|s| s.delay_after).collect();
        assert_eq!(pauses, vec![MS(2), MS(32), MS(2)]);
    }

    #[test]
    fn a_line_delay_alone_paces_by_line_and_keeps_text_together() {
        let steps = opts(Newline::Cr, 0, 40).plan(b"one\ntwo\n");

        assert_eq!(
            steps,
            vec![
                Step {
                    bytes: b"one\r".to_vec(),
                    delay_after: MS(40)
                },
                Step {
                    bytes: b"two\r".to_vec(),
                    delay_after: MS(40)
                },
            ]
        );
    }

    #[test]
    fn a_multibyte_character_is_never_split() {
        let steps = opts(Newline::Lf, 1, 0).plan("a\u{4e2d}b".as_bytes());

        assert_eq!(steps.len(), 3);
        assert_eq!(steps[1].bytes, "\u{4e2d}".as_bytes());
    }

    #[test]
    fn bytes_that_are_not_utf8_go_one_at_a_time_and_survive() {
        // A GBK byte pair is not valid UTF-8. It must reach the device unchanged.
        let input = [0xD6, 0xD0, b'x', 0xFF];
        let steps = opts(Newline::Lf, 1, 0).plan(&input);

        assert_eq!(sent(&steps), input);
        assert!(steps.iter().all(|s| s.delay_after == MS(1)));
    }

    #[test]
    fn nul_and_escape_bytes_pass_through_untouched() {
        let steps = opts(Newline::Lf, 0, 0).plan(&[0x00, 0x1B, b'[', b'A']);

        assert_eq!(sent(&steps), [0x00, 0x1B, b'[', b'A']);
    }

    #[test]
    fn the_total_pause_never_shrinks_when_a_delay_grows() {
        // Monotonic: more delay set, never less time spent.
        let input = b"ab\ncd\n";
        let total = |c: u64, l: u64| -> Duration {
            opts(Newline::Lf, c, l)
                .plan(input)
                .iter()
                .map(|s| s.delay_after)
                .sum()
        };

        for c in [0, 1, 5, 20] {
            for l in [0, 10, 50] {
                assert!(total(c + 1, l) >= total(c, l), "char {c} line {l}");
                assert!(total(c, l + 1) >= total(c, l), "char {c} line {l}");
            }
        }
    }

    #[test]
    fn delays_above_the_limit_are_refused_and_the_limit_itself_is_allowed() {
        let ok = SendOptions {
            char_delay: DELAY_MAX,
            line_delay: DELAY_MAX,
            ..SendOptions::default()
        };
        let long_char = SendOptions {
            char_delay: DELAY_MAX + MS(1),
            ..SendOptions::default()
        };
        let long_line = SendOptions {
            line_delay: DELAY_MAX + MS(1),
            ..SendOptions::default()
        };

        assert_eq!(ok.validate(), Ok(()));
        assert_eq!(
            long_char.validate(),
            Err(SendOptionsError::DelayTooLong {
                field: "character delay"
            })
        );
        assert_eq!(
            long_line.validate(),
            Err(SendOptionsError::DelayTooLong {
                field: "line delay"
            })
        );
    }

    #[test]
    fn the_refusal_names_the_field_and_the_limit() {
        let text = SendOptionsError::DelayTooLong {
            field: "line delay",
        }
        .to_string();

        assert!(
            text.contains("line delay") && text.contains("5000"),
            "{text}"
        );
    }

    #[test]
    fn send_paced_writes_every_step_in_order_and_sleeps_between() {
        let link = MemLink::new(ConsoleMode::Silent);
        let steps = opts(Newline::Lf, 3, 10).plan(b"a\nb");
        let mut slept = Vec::new();

        send_paced(&*link, &steps, &mut |d| slept.push(d)).expect("link is open");

        assert_eq!(link.written(), b"a\nb");
        assert_eq!(slept, vec![MS(3), MS(13), MS(3)]);
    }

    #[test]
    fn send_paced_does_not_sleep_when_there_is_no_pause() {
        let link = MemLink::new(ConsoleMode::Silent);
        let steps = SendOptions::default().plan(b"ls\r");
        let mut slept = Vec::new();

        send_paced(&*link, &steps, &mut |d| slept.push(d)).expect("link is open");

        assert!(slept.is_empty());
        assert_eq!(link.written(), b"ls\r\n");
    }

    #[test]
    fn send_paced_stops_at_the_first_failed_write() {
        let link = MemLink::new(ConsoleMode::Silent);
        link.disconnect();
        let steps = opts(Newline::Lf, 3, 0).plan(b"abc");
        let mut slept = 0;

        let result = send_paced(&*link, &steps, &mut |_| slept += 1);

        assert!(result.is_err());
        assert_eq!(slept, 0);
        assert!(link.written().is_empty());
    }

    /// A link that records whether each write was marked secret.
    struct KindRecorder(std::sync::Mutex<Vec<bool>>);

    impl ByteLink for KindRecorder {
        fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(bytes.is_secret());
            Ok(())
        }
        fn subscribe(&self) -> tokio::sync::broadcast::Receiver<crate::link::RxChunk> {
            tokio::sync::broadcast::channel(1).1
        }
        fn state(&self) -> crate::link::LinkState {
            crate::link::LinkState::Open
        }
    }

    #[test]
    fn send_paced_writes_plain_bytes_never_secret_ones() {
        // RL-03: typed text is plain. Credentials go through their own path.
        let link = KindRecorder(std::sync::Mutex::new(Vec::new()));
        let steps = opts(Newline::Lf, 1, 0).plan(b"abc");

        send_paced(&link, &steps, &mut |_| {}).expect("link is open");

        let kinds = link.0.lock().expect("no panic while held").clone();
        assert_eq!(kinds, vec![false, false, false]);
    }

    #[derive(Default)]
    struct FakeLine {
        calls: Vec<&'static str>,
        fail_set: bool,
        fail_clear: bool,
    }

    impl BreakLine for FakeLine {
        fn set_break(&mut self) -> Result<(), SerialError> {
            self.calls.push("set");
            if self.fail_set {
                Err(SerialError::Gone)
            } else {
                Ok(())
            }
        }
        fn clear_break(&mut self) -> Result<(), SerialError> {
            self.calls.push("clear");
            if self.fail_clear {
                Err(SerialError::Gone)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn break_is_set_held_then_cleared_in_that_order() {
        let mut line = FakeLine::default();
        let mut waited = Vec::new();

        let r = send_break(&mut line, BREAK_HOLD, &mut |d| waited.push(d));

        assert_eq!(r, Ok(()));
        assert_eq!(line.calls, ["set", "clear"]);
        assert_eq!(waited, [BREAK_HOLD]);
    }

    #[test]
    fn a_break_that_cannot_start_is_reported_and_does_not_wait() {
        let mut line = FakeLine {
            fail_set: true,
            ..FakeLine::default()
        };
        let mut waited = Vec::new();

        let r = send_break(&mut line, BREAK_HOLD, &mut |d| waited.push(d));

        assert_eq!(r, Err(SerialError::Gone));
        assert!(waited.is_empty());
        assert_eq!(line.calls, ["set"]);
    }

    #[test]
    fn a_failed_release_is_reported() {
        let mut line = FakeLine {
            fail_clear: true,
            ..FakeLine::default()
        };

        let r = send_break(&mut line, BREAK_HOLD, &mut |_| {});

        assert_eq!(r, Err(SerialError::Gone));
    }
}
