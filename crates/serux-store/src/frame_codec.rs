//! Encoding of raw bytes into `conn-<id>.jsonl` frames and back (RL-16, AC-49).
//!
//! `utf8` is used only when the bytes are valid UTF-8, so the text in the file
//! is exactly what was on the wire. Everything else is `b64`, so no byte is
//! ever replaced or dropped.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serux_types::frame::{Direction, Encoding, FrameBody, LogFrame, Stream, SubChannel};
use time::OffsetDateTime;

use crate::StoreError;

/// Format version written into every frame.
pub const FRAME_VERSION: u32 = 1;

/// Choose the encoding for `bytes` and return it with the `data` string.
pub fn encode_bytes(bytes: &[u8]) -> (Encoding, String) {
    // Valid UTF-8 survives the JSON string round trip unchanged, NUL and other
    // control bytes included, so no escaping decision is needed here.
    match std::str::from_utf8(bytes) {
        Ok(text) => (Encoding::Utf8, text.to_owned()),
        Err(_) => (Encoding::B64, STANDARD.encode(bytes)),
    }
}

/// The bytes a frame stands for. A credential frame carries none.
pub fn decode_body(body: &FrameBody) -> Result<Option<Vec<u8>>, StoreError> {
    match body {
        FrameBody::Data {
            enc: Encoding::Utf8,
            data,
        } => Ok(Some(data.as_bytes().to_vec())),
        FrameBody::Data {
            enc: Encoding::B64,
            data,
        } => STANDARD
            .decode(data)
            .map(Some)
            .map_err(|e| StoreError::InvalidFrameData(e.to_string())),
        FrameBody::SecretRedacted => Ok(None),
    }
}

/// One data frame for `bytes`, without the trailing newline.
pub fn data_frame(dir: Direction, ts: OffsetDateTime, bytes: &[u8]) -> LogFrame {
    let (enc, data) = encode_bytes(bytes);
    LogFrame {
        v: FRAME_VERSION,
        ts,
        dir,
        ch: None,
        action: None,
        stream: None,
        body: FrameBody::Data { enc, data },
    }
}

/// One data frame of the output of an SSH exec action. It sits in the connection's
/// log among the terminal frames; `ch`, `action` and `stream` tell them apart.
pub fn exec_frame(action: &str, stream: Stream, ts: OffsetDateTime, bytes: &[u8]) -> LogFrame {
    LogFrame {
        ch: Some(SubChannel::Exec),
        action: Some(action.to_owned()),
        stream: Some(stream),
        ..data_frame(Direction::Rx, ts, bytes)
    }
}

/// One credential frame. It records that a secret went through, and nothing else.
pub fn secret_frame(dir: Direction, ts: OffsetDateTime) -> LogFrame {
    LogFrame {
        v: FRAME_VERSION,
        ts,
        dir,
        ch: None,
        action: None,
        stream: None,
        body: FrameBody::SecretRedacted,
    }
}

/// What `read_frames` found in a log.
#[derive(Debug, PartialEq)]
pub struct ReadFrames {
    pub frames: Vec<LogFrame>,
    /// True when the last line was cut off by a crash and was left out.
    pub dropped_partial_tail: bool,
}

/// Parse a whole log. A last line without a newline that does not parse is a
/// crash leftover and is dropped. A bad line anywhere else is an error, because
/// it means the file was damaged, not just cut short.
pub fn read_frames(text: &str) -> Result<ReadFrames, StoreError> {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    let mut frames = Vec::new();
    let mut dropped_partial_tail = false;
    for (index, line) in lines.iter().enumerate() {
        // Text that ends in a newline leaves one empty piece after the split.
        if index == last && line.is_empty() {
            continue;
        }
        match serde_json::from_str::<LogFrame>(line) {
            Ok(frame) => frames.push(frame),
            // Only the piece after the final newline can be a crash leftover:
            // every earlier line was ended by a newline, so it was written whole.
            Err(_) if index == last => dropped_partial_tail = true,
            Err(e) => {
                return Err(StoreError::CorruptFrame {
                    line: index + 1,
                    reason: e.to_string(),
                })
            }
        }
    }
    Ok(ReadFrames {
        frames,
        dropped_partial_tail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use time::macros::datetime;

    fn ts() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05.000000001 UTC)
    }

    fn round_trip(bytes: &[u8]) -> Vec<u8> {
        let frame = data_frame(Direction::Rx, ts(), bytes);
        let line = serde_json::to_string(&frame).unwrap();
        let back: LogFrame = serde_json::from_str(&line).unwrap();
        decode_body(&back.body).unwrap().unwrap()
    }

    #[test]
    fn valid_utf8_uses_utf8() {
        assert_eq!(
            encode_bytes("login: \u{4e2d}\u{6587}".as_bytes()).0,
            Encoding::Utf8
        );
        assert_eq!(encode_bytes(b"").0, Encoding::Utf8);
    }

    #[test]
    fn invalid_utf8_uses_b64() {
        let gbk = [0xD6, 0xD0, 0xCE, 0xC4];
        let half_char = &"\u{4e2d}".as_bytes()[..2];

        assert_eq!(encode_bytes(&gbk).0, Encoding::B64);
        assert_eq!(encode_bytes(half_char).0, Encoding::B64);
        assert_eq!(encode_bytes(&[0xff, 0xfe]).0, Encoding::B64);
    }

    #[test]
    fn nul_and_control_bytes_survive_as_utf8() {
        let bytes = b"a\x00b\x1b[31m\r\n\x07";

        assert_eq!(encode_bytes(bytes).0, Encoding::Utf8);
        assert_eq!(round_trip(bytes), bytes);
    }

    #[test]
    fn fixed_awkward_inputs_round_trip_byte_for_byte() {
        let cases: [&[u8]; 6] = [
            b"",
            b"\x00",
            &[0xD6, 0xD0, 0xCE, 0xC4],
            &[0xE4, 0xB8],
            &[0xF0, 0x9F, 0x98],
            b"line\r\nnext\n",
        ];
        for bytes in cases {
            assert_eq!(round_trip(bytes), bytes, "{bytes:?}");
        }
    }

    #[test]
    fn a_frame_is_always_exactly_one_line() {
        for bytes in [&b"a\nb\r\nc"[..], &[0u8, 10, 13, 0xff][..]] {
            let line = serde_json::to_string(&data_frame(Direction::Tx, ts(), bytes)).unwrap();

            assert!(!line.contains('\n') && !line.contains('\r'), "{line}");
        }
    }

    #[test]
    fn secret_frame_carries_no_bytes() {
        let frame = secret_frame(Direction::Tx, ts());

        assert_eq!(decode_body(&frame.body).unwrap(), None);
        assert_eq!(frame.v, FRAME_VERSION);
    }

    #[test]
    fn bad_b64_is_an_error_not_a_panic() {
        let body = FrameBody::Data {
            enc: Encoding::B64,
            data: "***".into(),
        };

        assert!(matches!(
            decode_body(&body),
            Err(StoreError::InvalidFrameData(_))
        ));
    }

    fn log_of(frames: &[LogFrame]) -> String {
        frames
            .iter()
            .map(|f| serde_json::to_string(f).unwrap() + "\n")
            .collect()
    }

    #[test]
    fn read_returns_every_complete_frame() {
        let frames = vec![
            data_frame(Direction::Rx, ts(), b"abc"),
            secret_frame(Direction::Tx, ts()),
            data_frame(Direction::Rx, ts(), &[0xff]),
        ];
        let got = read_frames(&log_of(&frames)).unwrap();

        assert_eq!(
            got,
            ReadFrames {
                frames,
                dropped_partial_tail: false
            }
        );
        assert_eq!(read_frames("").unwrap().frames, vec![]);
    }

    #[test]
    fn a_cut_off_last_line_is_dropped_and_reading_continues() {
        let first = data_frame(Direction::Rx, ts(), b"abc");
        let mut text = log_of(std::slice::from_ref(&first));
        let second = serde_json::to_string(&data_frame(Direction::Rx, ts(), b"def")).unwrap();
        text.push_str(&second[..second.len() / 2]);

        let got = read_frames(&text).unwrap();

        assert_eq!(got.frames, vec![first]);
        assert!(got.dropped_partial_tail);
    }

    #[test]
    fn a_complete_last_line_without_newline_is_kept() {
        let only = data_frame(Direction::Rx, ts(), b"abc");
        let text = serde_json::to_string(&only).unwrap();

        let got = read_frames(&text).unwrap();

        assert_eq!(got.frames, vec![only]);
        assert!(!got.dropped_partial_tail);
    }

    #[test]
    fn a_bad_line_in_the_middle_is_an_error_with_its_number() {
        let good = serde_json::to_string(&data_frame(Direction::Rx, ts(), b"x")).unwrap();
        let text = format!("{good}\n{{\"v\":1,oops\n{good}\n");

        match read_frames(&text) {
            Err(StoreError::CorruptFrame { line, .. }) => assert_eq!(line, 2),
            other => panic!("expected CorruptFrame, got {other:?}"),
        }
    }

    #[test]
    fn a_newline_terminated_bad_last_line_is_also_an_error() {
        // The newline proves the writer finished the line, so it is damage, not a cut.
        let good = serde_json::to_string(&data_frame(Direction::Rx, ts(), b"x")).unwrap();
        let text = format!("{good}\nnot json\n");

        assert!(matches!(
            read_frames(&text),
            Err(StoreError::CorruptFrame { line: 2, .. })
        ));
    }

    proptest! {
        // AC-49, RL-16: any byte sequence comes back unchanged.
        #[test]
        fn any_bytes_round_trip(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
            prop_assert_eq!(round_trip(&bytes), bytes);
        }

        #[test]
        fn any_bytes_round_trip_through_a_whole_log(
            chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..64), 0..16)
        ) {
            let frames: Vec<_> = chunks.iter().map(|c| data_frame(Direction::Rx, ts(), c)).collect();
            let got = read_frames(&log_of(&frames)).unwrap();
            let back: Vec<Vec<u8>> = got
                .frames
                .iter()
                .map(|f| decode_body(&f.body).unwrap().unwrap())
                .collect();
            prop_assert_eq!(back, chunks);
            prop_assert!(!got.dropped_partial_tail);
        }
    }
}
