//! Reads the output of one SSH exec action back from `conn-<id>.jsonl`
//! (DESIGN.md 4.9.6 `read_action_output`, 4.13, T128).
//!
//! The log holds the exec output frames of every action of a connection among the
//! terminal frames. This picks the ones that carry the action's id, in the order
//! they arrived, with stdout and stderr merged, and returns a window of them. It
//! reads one line at a time, so a large log is not loaded.

use std::io::BufRead;

use serux_types::frame::{LogFrame, SubChannel};

use crate::frame_codec::decode_body;
use crate::StoreError;

/// One window of an action's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionOutput {
    pub bytes: Vec<u8>,
    /// Where `bytes` starts in the whole output.
    pub offset: u64,
    /// The size of the whole output.
    pub total_bytes: u64,
    /// There is more output after this window.
    pub has_more: bool,
}

#[derive(Debug)]
pub enum ActionOutputError {
    /// The log holds no output frame for this action.
    NoSuchAction,
    /// `offset` is past the end of the output.
    OffsetOutOfRange {
        total_bytes: u64,
    },
    Store(StoreError),
}

impl From<StoreError> for ActionOutputError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<std::io::Error> for ActionOutputError {
    fn from(e: std::io::Error) -> Self {
        Self::Store(e.into())
    }
}

/// Read `max_bytes` of the output of `action` starting at `offset`.
///
/// An action that ran and printed nothing has no frame, so it is `NoSuchAction`
/// here; the caller knows the action from the conversation and treats that as an
/// empty output.
pub fn read_action_output<R: BufRead>(
    mut source: R,
    action: &str,
    offset: u64,
    max_bytes: usize,
) -> Result<ActionOutput, ActionOutputError> {
    let mut seen = false;
    let mut total = 0u64;
    let mut window = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if source.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        // A line that does not parse is either the terminal's or a crash leftover:
        // this reader only wants whole exec frames, so it skips it.
        let Ok(frame) = serde_json::from_slice::<LogFrame>(&buf) else {
            continue;
        };
        if frame.ch != Some(SubChannel::Exec) || frame.action.as_deref() != Some(action) {
            continue;
        }
        seen = true;
        let Some(bytes) = decode_body(&frame.body)? else {
            continue;
        };
        take_window(&bytes, total, offset, max_bytes, &mut window);
        total += bytes.len() as u64;
    }
    if !seen {
        return Err(ActionOutputError::NoSuchAction);
    }
    if offset > total {
        return Err(ActionOutputError::OffsetOutOfRange { total_bytes: total });
    }
    let end = offset + window.len() as u64;
    Ok(ActionOutput {
        bytes: window,
        offset,
        total_bytes: total,
        has_more: end < total,
    })
}

/// Copy the part of `bytes` (which starts at `start` in the whole output) that
/// falls in `offset..offset + max_bytes` and is not yet in `window`.
fn take_window(bytes: &[u8], start: u64, offset: u64, max_bytes: usize, window: &mut Vec<u8>) {
    let room = max_bytes.saturating_sub(window.len());
    let end = start + bytes.len() as u64;
    if room == 0 || end <= offset {
        return;
    }
    let from = offset.saturating_sub(start) as usize;
    let to = (from + room).min(bytes.len());
    window.extend_from_slice(&bytes[from..to]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{data_frame, exec_frame};
    use serux_types::frame::{Direction, Stream};
    use time::macros::datetime;
    use time::OffsetDateTime;

    fn ts() -> OffsetDateTime {
        datetime!(2026-11-26 10:00:00 UTC)
    }

    fn log(frames: &[LogFrame]) -> Vec<u8> {
        frames
            .iter()
            .flat_map(|f| {
                let mut line = serde_json::to_vec(f).unwrap();
                line.push(b'\n');
                line
            })
            .collect()
    }

    fn out(action: &str, stream: Stream, bytes: &[u8]) -> LogFrame {
        exec_frame(action, stream, ts(), bytes)
    }

    fn read(frames: &[LogFrame], action: &str, offset: u64, max: usize) -> ActionOutput {
        read_action_output(log(frames).as_slice(), action, offset, max).expect("read")
    }

    #[test]
    fn output_of_one_action_is_merged_in_arrival_order() {
        let frames = [
            out("a1", Stream::Stdout, b"one "),
            out("a1", Stream::Stderr, b"two "),
            out("a1", Stream::Stdout, b"three"),
        ];
        let got = read(&frames, "a1", 0, 100);
        assert_eq!(got.bytes, b"one two three");
        assert_eq!((got.offset, got.total_bytes, got.has_more), (0, 13, false));
    }

    #[test]
    fn other_actions_and_terminal_frames_are_not_mixed_in() {
        let frames = [
            data_frame(Direction::Rx, ts(), b"terminal"),
            out("a2", Stream::Stdout, b"other"),
            out("a1", Stream::Stdout, b"mine"),
        ];
        assert_eq!(read(&frames, "a1", 0, 100).bytes, b"mine");
    }

    #[test]
    fn a_window_starts_at_the_offset_across_frame_boundaries() {
        let frames = [
            out("a1", Stream::Stdout, b"0123"),
            out("a1", Stream::Stdout, b"4567"),
            out("a1", Stream::Stdout, b"89"),
        ];
        let got = read(&frames, "a1", 2, 5);
        assert_eq!(got.bytes, b"23456");
        assert_eq!((got.offset, got.total_bytes, got.has_more), (2, 10, true));
        let rest = read(&frames, "a1", 7, 5);
        assert_eq!(rest.bytes, b"789");
        assert!(!rest.has_more);
    }

    #[test]
    fn an_offset_at_the_end_is_empty_and_past_the_end_is_an_error() {
        let frames = [out("a1", Stream::Stdout, b"abc")];
        let end = read(&frames, "a1", 3, 10);
        assert!(end.bytes.is_empty() && !end.has_more);
        let err = read_action_output(log(&frames).as_slice(), "a1", 4, 10).unwrap_err();
        assert!(matches!(
            err,
            ActionOutputError::OffsetOutOfRange { total_bytes: 3 }
        ));
    }

    #[test]
    fn an_action_with_no_frame_is_no_such_action() {
        let frames = [out("a1", Stream::Stdout, b"abc")];
        let err = read_action_output(log(&frames).as_slice(), "zz", 0, 10).unwrap_err();
        assert!(matches!(err, ActionOutputError::NoSuchAction));
    }

    #[test]
    fn bytes_that_are_not_utf8_come_back_unchanged() {
        let frames = [out("a1", Stream::Stdout, &[0xD6, 0xD0, 0xFF])];
        assert_eq!(read(&frames, "a1", 0, 10).bytes, [0xD6, 0xD0, 0xFF]);
    }

    #[test]
    fn a_cut_off_last_line_is_skipped() {
        let mut bytes = log(&[out("a1", Stream::Stdout, b"abc")]);
        bytes.extend_from_slice(b"{\"v\":1,\"ts\":\"2026");
        let got = read_action_output(bytes.as_slice(), "a1", 0, 10).unwrap();
        assert_eq!(got.bytes, b"abc");
    }
}
