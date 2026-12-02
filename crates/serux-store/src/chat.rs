//! Append-only `chat.jsonl`: what went to the model (redacted) and what came
//! back (DESIGN.md 4.13, T47 line format).
//!
//! One JSON object per line: `v`, `seq`, `ts`, `turn`, `kind`, `endpoint`,
//! `model`, `prompt_version` (`out` only), `body`, `usage` (`in` only, may be
//! null). Only `out` and `in` are written here; `tool` and `note` lines belong
//! to the conversation loop.
//!
//! Last line of defence (RL-03, RL-08): a line that holds one of the device's
//! credential values is refused with an error and nothing is written.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

use serde_json::{json, Map, Value};
use time::OffsetDateTime;

use crate::StoreError;

/// Value of the `v` field.
pub const CHAT_LINE_VERSION: u32 = 1;
/// Credential values shorter than this are not matched, as in the redactor.
pub const MIN_SECRET_LEN: usize = 4;

/// Who and when a line belongs to.
#[derive(Debug, Clone, Copy)]
pub struct ChatTurn<'a> {
    pub ts: OffsetDateTime,
    pub turn: u64,
    pub endpoint: &'a str,
    pub model: &'a str,
}

pub struct ChatWriter {
    file: File,
    next_seq: u64,
    /// The file may end in a partial line (crash or failed write); start the
    /// next line on a fresh one so lines never merge.
    break_first: bool,
}

impl ChatWriter {
    /// Open for appending, creating the file. `seq` continues after the last
    /// complete line already in it.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let existing = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let text = String::from_utf8_lossy(&existing);
        let next_seq = text
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.get("seq").and_then(Value::as_u64))
            .next_back()
            .map_or(0, |s| s + 1);
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            file,
            next_seq,
            break_first: !existing.is_empty() && existing.last() != Some(&b'\n'),
        })
    }

    /// The `seq` the next line gets, which is also how many lines there are.
    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    /// The `out` line of a turn: the new redacted messages, not the history.
    pub fn append_out(
        &mut self,
        turn: &ChatTurn<'_>,
        prompt_version: &str,
        body: &Value,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let mut line = self.base("out", turn, body);
        line.insert("prompt_version".into(), json!(prompt_version));
        self.write(line, body, secrets)
    }

    /// The `in` line of a turn: the complete content blocks and the usage.
    pub fn append_in(
        &mut self,
        turn: &ChatTurn<'_>,
        body: &Value,
        usage: Option<&Value>,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let mut line = self.base("in", turn, body);
        line.insert("usage".into(), usage.cloned().unwrap_or(Value::Null));
        self.write(line, body, secrets)
    }

    /// The `tool` line: one result that went into the history. Body:
    /// `call_id`, `content` (redacted), `is_error`.
    pub fn append_tool(
        &mut self,
        turn: &ChatTurn<'_>,
        body: &Value,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let line = self.base("tool", turn, body);
        self.write(line, body, secrets)
    }

    /// The `note` line: why the record differs from what happened (for the
    /// window only, never part of the wire history). Body: `what` and details.
    pub fn append_note(
        &mut self,
        turn: &ChatTurn<'_>,
        body: &Value,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let line = self.base("note", turn, body);
        self.write(line, body, secrets)
    }

    /// The `feedback` line: how the person rated one answer (DESIGN.md 4.13.4).
    /// It takes the next `seq` like any line, and never goes to the model.
    pub fn append_feedback(
        &mut self,
        turn: &ChatTurn<'_>,
        feedback: &crate::feedback::Feedback,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let body = feedback.body();
        let line = self.base("feedback", turn, &body);
        self.write(line, &body, secrets)
    }

    fn base(&self, kind: &str, turn: &ChatTurn<'_>, body: &Value) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("v".into(), json!(CHAT_LINE_VERSION));
        m.insert("seq".into(), json!(self.next_seq));
        m.insert("ts".into(), json!(format_ts(turn.ts)));
        m.insert("turn".into(), json!(turn.turn));
        m.insert("kind".into(), json!(kind));
        m.insert("endpoint".into(), json!(turn.endpoint));
        m.insert("model".into(), json!(turn.model));
        m.insert("body".into(), body.clone());
        m
    }

    /// Check, then write the line in one call. A refused or failed line does
    /// not use up its `seq`.
    fn write(
        &mut self,
        line: Map<String, Value>,
        body: &Value,
        secrets: &[&str],
    ) -> Result<u64, StoreError> {
        let line = Value::Object(line);
        let mut text = serde_json::to_string(&line)
            .map_err(|e| StoreError::InvalidFrameData(e.to_string()))?;
        if holds_secret(body, secrets) || holds_secret(&line, secrets) || has_secret(&text, secrets)
        {
            return Err(StoreError::ChatLineHoldsCredential);
        }
        text.push('\n');
        if self.break_first {
            text.insert(0, '\n');
        }
        if let Err(e) = self
            .file
            .write_all(text.as_bytes())
            .and_then(|()| self.file.flush())
        {
            self.break_first = true;
            return Err(e.into());
        }
        self.break_first = false;
        self.next_seq += 1;
        Ok(self.next_seq - 1)
    }
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ`, always UTC with three fraction digits.
fn format_ts(ts: OffsetDateTime) -> String {
    let t = ts.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

fn has_secret(text: &str, secrets: &[&str]) -> bool {
    secrets
        .iter()
        .any(|s| s.len() >= MIN_SECRET_LEN && text.contains(s))
}

/// Whether `body` holds a credential value, as plain text or inside an
/// escaped string. Strings and object keys are compared after JSON unescaping.
pub fn holds_secret(body: &Value, secrets: &[&str]) -> bool {
    match body {
        Value::String(s) => has_secret(s, secrets),
        Value::Array(items) => items.iter().any(|v| holds_secret(v, secrets)),
        Value::Object(map) => map
            .iter()
            .any(|(k, v)| has_secret(k, secrets) || holds_secret(v, secrets)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serde_json::json;
    use time::macros::datetime;

    fn turn(n: u64) -> ChatTurn<'static> {
        ChatTurn {
            ts: datetime!(2026-11-22 08:30:05.007 UTC),
            turn: n,
            endpoint: "lab",
            model: "model-x",
        }
    }

    fn lines(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn open(dir: &TempDir) -> (ChatWriter, std::path::PathBuf) {
        let path = dir.path().join("chat.jsonl");
        (ChatWriter::open(&path).unwrap(), path)
    }

    #[test]
    fn next_seq_counts_the_lines_before_and_after_a_reopen() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);
        assert_eq!(w.next_seq(), 0);
        w.append_out(&turn(1), "p1", &json!({"messages": []}), &[])
            .unwrap();

        assert_eq!(w.next_seq(), 1);
        assert_eq!(ChatWriter::open(&path).unwrap().next_seq(), 1);
    }

    #[test]
    fn an_out_line_has_the_documented_fields() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);

        let body = json!([{"role": "user", "content": "show version"}]);
        w.append_out(&turn(1), "p1", &body, &[]).unwrap();

        let l = &lines(&path)[0];
        assert_eq!(l["v"], 1);
        assert_eq!(l["seq"], 0);
        assert_eq!(l["ts"], "2026-11-22T08:30:05.007Z");
        assert_eq!(l["turn"], 1);
        assert_eq!(l["kind"], "out");
        assert_eq!(l["endpoint"], "lab");
        assert_eq!(l["model"], "model-x");
        assert_eq!(l["prompt_version"], "p1");
        assert_eq!(l["body"], body);
        assert!(l.get("usage").is_none());
    }

    #[test]
    fn an_in_line_has_usage_and_no_prompt_version() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);

        let usage = json!({"input_tokens": 10, "output_tokens": 3});
        let blocks = json!([{"type": "text", "text": "ok"}]);
        w.append_in(&turn(1), &blocks, Some(&usage), &[]).unwrap();
        w.append_in(&turn(2), &json!([]), None, &[]).unwrap();

        let all = lines(&path);
        assert_eq!(all[0]["kind"], "in");
        assert_eq!(all[0]["usage"], usage);
        assert!(all[0].get("prompt_version").is_none());
        assert!(all[1]["usage"].is_null());
        assert!(all[1].as_object().unwrap().contains_key("usage"));
    }

    #[test]
    fn the_timestamp_always_has_three_fraction_digits() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);
        let mut t = turn(1);
        t.ts = datetime!(2026-11-22 08:30:05 UTC);

        w.append_out(&t, "p1", &json!([]), &[]).unwrap();

        assert_eq!(lines(&path)[0]["ts"], "2026-11-22T08:30:05.000Z");
    }

    #[test]
    fn seq_grows_and_lines_are_only_appended_across_reopen() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);
        w.append_out(&turn(1), "p1", &json!(["a"]), &[]).unwrap();
        w.append_in(&turn(1), &json!(["b"]), None, &[]).unwrap();
        let before = std::fs::read_to_string(&path).unwrap();
        drop(w);

        let mut again = ChatWriter::open(&path).unwrap();
        let seq = again
            .append_out(&turn(2), "p1", &json!(["c"]), &[])
            .unwrap();

        assert_eq!(seq, 2);
        assert!(std::fs::read_to_string(&path).unwrap().starts_with(&before));
        let all = lines(&path);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2]["seq"], 2);
    }

    #[test]
    fn a_partial_last_line_is_not_extended() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);
        w.append_out(&turn(1), "p1", &json!(["a"]), &[]).unwrap();
        drop(w);
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str("{\"v\":1,\"seq\":1,\"ts");
        std::fs::write(&path, text).unwrap();

        let mut again = ChatWriter::open(&path).unwrap();
        let seq = again.append_in(&turn(1), &json!(["b"]), None, &[]).unwrap();

        assert_eq!(seq, 1);
        let text = std::fs::read_to_string(&path).unwrap();
        let last = text.lines().last().unwrap();
        assert!(serde_json::from_str::<Value>(last).is_ok());
    }

    #[test]
    fn a_credential_value_is_refused_and_nothing_is_written() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);

        let body = json!([{"content": "login with hunter2-pass please"}]);
        let err = w.append_out(&turn(1), "p1", &body, &["hunter2-pass"]);

        assert!(matches!(err, Err(StoreError::ChatLineHoldsCredential)));
        assert!(!err.unwrap_err().to_string().contains("hunter2"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        // The refused line did not use up a seq.
        let seq = w.append_out(&turn(1), "p1", &json!(["ok"]), &["hunter2-pass"]);
        assert_eq!(seq.unwrap(), 0);
    }

    #[test]
    fn a_tool_line_has_the_tool_kind_and_is_checked_for_credentials() {
        let dir = TempDir::new();
        let (mut w, path) = open(&dir);
        let ok = json!({"call_id": "t1", "content": "fine", "is_error": false});
        let bad = json!({"call_id": "t2", "content": "key s3cr3t-value", "is_error": false});

        w.append_tool(&turn(1), &ok, &["s3cr3t-value"]).unwrap();
        let refused = w.append_tool(&turn(1), &bad, &["s3cr3t-value"]);

        assert!(matches!(refused, Err(StoreError::ChatLineHoldsCredential)));
        let got = lines(&path);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0]["kind"], "tool");
        assert_eq!(got[0]["body"]["call_id"], "t1");
    }

    #[test]
    fn an_in_line_is_checked_too() {
        let dir = TempDir::new();
        let (mut w, _) = open(&dir);

        let blocks = json!([{"type": "text", "text": "the key is s3cr3t-value"}]);

        assert!(w
            .append_in(&turn(1), &blocks, None, &["s3cr3t-value"])
            .is_err());
    }

    #[test]
    fn a_credential_that_json_escapes_is_still_found() {
        let secret = "pa\"ss\\word";
        let body = json!([{"content": format!("x {secret} y")}]);

        assert!(holds_secret(&body, &[secret]));
    }

    #[test]
    fn a_credential_in_a_key_or_nested_value_is_found() {
        let nested = json!({"a": [{"b": "xx topsecret yy"}]});
        let keyed = json!({"topsecret": 1});

        assert!(holds_secret(&nested, &["topsecret"]));
        assert!(holds_secret(&keyed, &["topsecret"]));
    }

    #[test]
    fn short_values_are_not_matched_and_clean_text_passes() {
        let body = json!([{"content": "abc 12 xyz"}]);

        assert!(!holds_secret(&body, &["abc"]));
        assert!(!holds_secret(&body, &[""]));
        assert!(!holds_secret(&body, &["other-secret"]));
        assert!(holds_secret(&json!("abcd"), &["abcd"]));
    }
}
