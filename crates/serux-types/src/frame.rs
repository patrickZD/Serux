//! Session log frames (DESIGN.md 4.13, RL-16).
//!
//! One frame is one line of `conn-<id>.jsonl`. This module only defines the
//! shape. Choosing `utf8` or `b64` and writing lines belongs to the store (T12).

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Which way the bytes travelled, from the device's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Rx,
    Tx,
}

/// How `data` encodes the raw bytes. `utf8` only when decoding and re-encoding
/// gives back the same bytes, otherwise `b64` (RL-16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Encoding {
    Utf8,
    B64,
}

/// What the frame holds. A credential frame has no `data`, `enc` or length
/// at all, so nothing about the secret can leak through the log (RL-03, AC-50).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FrameBody {
    Data { enc: Encoding, data: String },
    SecretRedacted,
}

/// The sub-channel a frame belongs to. A frame without one is terminal bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubChannel {
    /// Output of one SSH exec channel (DESIGN.md 4.13, T128).
    Exec,
}

/// Which output stream of an exec channel the bytes came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stream {
    Stdout,
    Stderr,
}

/// One line of a `conn-<id>.jsonl` file.
///
/// `ch`, `action` and `stream` are only set on a sub-channel frame. They are plain
/// optional fields and `kind` stays `data`, because a reader that meets an unknown
/// `kind` rejects the whole log, while it ignores an unknown field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogFrame {
    /// Format version of this line.
    pub v: u32,
    /// RFC 3339 UTC with nanosecond precision.
    #[serde(with = "time::serde::rfc3339")]
    pub ts: OffsetDateTime,
    pub dir: Direction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ch: Option<SubChannel>,
    /// The id of the AI action whose output this is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
    #[serde(flatten)]
    pub body: FrameBody,
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    fn ts() -> time::OffsetDateTime {
        datetime!(2026-11-17 13:04:05.123456789 UTC)
    }

    #[test]
    fn data_frame_serializes_with_the_documented_fields() {
        let frame = LogFrame {
            v: 1,
            ts: ts(),
            dir: Direction::Rx,
            ch: None,
            action: None,
            stream: None,
            body: FrameBody::Data {
                enc: Encoding::Utf8,
                data: "login: ".into(),
            },
        };
        let json: serde_json::Value = serde_json::to_value(&frame).unwrap();

        assert_eq!(
            json,
            serde_json::json!({
                "v": 1,
                "ts": "2026-11-17T13:04:05.123456789Z",
                "dir": "rx",
                "kind": "data",
                "enc": "utf8",
                "data": "login: "
            })
        );
    }

    #[test]
    fn an_exec_frame_adds_three_optional_fields_and_keeps_kind_data() {
        let frame = LogFrame {
            v: 1,
            ts: ts(),
            dir: Direction::Rx,
            ch: Some(SubChannel::Exec),
            action: Some("act-1".into()),
            stream: Some(Stream::Stderr),
            body: FrameBody::Data {
                enc: Encoding::Utf8,
                data: "oops\n".into(),
            },
        };
        let json = serde_json::to_value(&frame).unwrap();

        assert_eq!(json["ch"], "exec");
        assert_eq!(json["action"], "act-1");
        assert_eq!(json["stream"], "stderr");
        assert_eq!(json["kind"], "data");
        assert_eq!(serde_json::from_value::<LogFrame>(json).unwrap(), frame);
    }

    #[test]
    fn a_v0_2_reader_ignores_the_new_fields() {
        // The frame shape of v0.2.x, copied here: no `ch`, `action` or `stream`.
        #[derive(Deserialize)]
        struct OldFrame {
            v: u32,
            dir: Direction,
            #[serde(flatten)]
            body: FrameBody,
        }
        let line = r#"{"v":1,"ts":"2026-11-17T13:04:05Z","dir":"rx","ch":"exec","action":"a","stream":"stdout","kind":"data","enc":"utf8","data":"x"}"#;

        let old: OldFrame = serde_json::from_str(line).unwrap();

        assert_eq!((old.v, old.dir), (1, Direction::Rx));
        assert!(matches!(old.body, FrameBody::Data { .. }));
    }

    #[test]
    fn an_unknown_kind_is_not_a_frame_so_exec_output_cannot_use_a_new_kind() {
        // Why exec output stays `kind = "data"`: the reader fails on a new kind.
        let line = r#"{"v":1,"ts":"2026-11-17T13:04:05Z","dir":"rx","kind":"exec_out","data":"x"}"#;

        assert!(serde_json::from_str::<LogFrame>(line).is_err());
    }

    #[test]
    fn secret_frame_has_no_data_enc_or_length() {
        // AC-50, RL-03: a credential frame carries nothing about the secret.
        let frame = LogFrame {
            v: 1,
            ts: ts(),
            dir: Direction::Tx,
            ch: None,
            action: None,
            stream: None,
            body: FrameBody::SecretRedacted,
        };
        let json = serde_json::to_value(&frame).unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();

        assert_eq!(keys, ["dir", "kind", "ts", "v"]);
        assert_eq!(json["kind"], "secret_redacted");
    }

    #[test]
    fn frames_round_trip_exactly() {
        let frames = [
            LogFrame {
                v: 1,
                ts: ts(),
                dir: Direction::Tx,
                ch: None,
                action: None,
                stream: None,
                body: FrameBody::Data {
                    enc: Encoding::B64,
                    data: "/+8=".into(),
                },
            },
            LogFrame {
                v: 1,
                ts: ts(),
                dir: Direction::Tx,
                ch: None,
                action: None,
                stream: None,
                body: FrameBody::SecretRedacted,
            },
        ];
        for frame in frames {
            let line = serde_json::to_string(&frame).unwrap();

            assert!(!line.contains('\n'), "one frame must be one line");
            assert_eq!(serde_json::from_str::<LogFrame>(&line).unwrap(), frame);
        }
    }

    #[test]
    fn unknown_values_are_rejected() {
        let base = r#"{"v":1,"ts":"2026-11-17T13:04:05Z","dir":"rx","kind":"data","enc":"utf8","data":"x"}"#;
        assert!(serde_json::from_str::<LogFrame>(base).is_ok());
        for bad in [
            base.replace("\"rx\"", "\"sideways\""),
            base.replace("\"data\",", "\"mystery\","),
            base.replace("\"utf8\"", "\"latin1\""),
            base.replace("2026-11-17T13:04:05Z", "yesterday"),
            base.replace(",\"data\":\"x\"", ""),
        ] {
            assert!(serde_json::from_str::<LogFrame>(&bad).is_err(), "{bad}");
        }
    }
}
