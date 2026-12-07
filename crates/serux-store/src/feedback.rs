//! Answer feedback kept in `chat.jsonl` (T159, DESIGN.md 3.6.5, 4.13.4).
//!
//! A `feedback` line says how the person rated one answer. Every change appends
//! a line; the last line of an answer wins. Nothing here reaches the model.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest note, in characters (`<FEEDBACK_NOTE_MAX>`).
pub const NOTE_MAX_CHARS: usize = 200;
/// Whether the answer solved the problem; `none` takes the result back.
pub const STATES: [&str; 5] = [
    "resolved_full",
    "resolved_partial",
    "not_resolved",
    "off_topic",
    "none",
];
/// The results that come with reasons: the answer did not fully work.
const WITH_REASONS: [&str; 2] = ["resolved_partial", "not_resolved"];
/// The reasons an answer did not fully work (DESIGN.md 3.6.5).
pub const TAGS: [&str; 8] = [
    "inaccurate",
    "incomplete",
    "too_vague",
    "not_actionable",
    "unclear_logic",
    "hard_to_read",
    "tone_or_safety",
    "other",
];

/// A Skill that was loaded in the turn of the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillUse {
    pub name: String,
    pub version: Option<String>,
}

/// One rating of one answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feedback {
    /// The `seq` of the `in` line the answer was written as.
    pub answer_seq: u64,
    pub state: String,
    pub tags: Vec<String>,
    /// The person marked the answer as a step worth reusing. It stands apart
    /// from the result: taking the result back leaves it alone.
    #[serde(default)]
    pub key_step: bool,
    pub note: String,
    pub endpoint_id: String,
    pub model: String,
    pub skills: Vec<SkillUse>,
    pub device_model: Option<String>,
}

/// Which field a rating was refused for. The window gets the name only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    State,
    Tags,
    Note,
}

impl Invalid {
    pub fn field(self) -> &'static str {
        match self {
            Invalid::State => "state",
            Invalid::Tags => "tags",
            Invalid::Note => "note",
        }
    }
}

impl Feedback {
    /// Whether the fields are in the fixed sets and within the limits.
    pub fn check(&self) -> Result<(), Invalid> {
        if !STATES.contains(&self.state.as_str()) {
            return Err(Invalid::State);
        }
        let known = self.tags.iter().all(|t| TAGS.contains(&t.as_str()));
        let twice = self
            .tags
            .iter()
            .enumerate()
            .any(|(i, t)| self.tags[..i].contains(t));
        // Reasons belong to a partial or failed answer only.
        let allowed = WITH_REASONS.contains(&self.state.as_str());
        if !known || twice || (!allowed && !self.tags.is_empty()) {
            return Err(Invalid::Tags);
        }
        let too_long = self.note.chars().count() > NOTE_MAX_CHARS;
        let one_line = !self.note.chars().any(char::is_control);
        if too_long || !one_line || (self.state == "none" && !self.note.is_empty()) {
            return Err(Invalid::Note);
        }
        Ok(())
    }

    /// The `body` of the `feedback` line: every key is written.
    pub fn body(&self) -> Value {
        // A struct of strings, numbers and lists always serializes.
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// The rating of each answer as the file stands: the last line of an answer
/// wins, and a last line with no result and no key step leaves the answer
/// without one. Lines that are not readable `feedback` lines, or that hold a
/// value outside the fixed sets (an earlier design's), are skipped.
pub fn latest(chat: &Path) -> BTreeMap<u64, Feedback> {
    let mut found = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(chat) else {
        return found;
    };
    for raw in text.lines() {
        let Ok(line) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        if line["v"] != 1 || line["kind"] != "feedback" {
            continue;
        }
        if let Ok(f) = serde_json::from_value::<Feedback>(line["body"].clone()) {
            if f.check().is_ok() {
                found.insert(f.answer_seq, f);
            }
        }
    }
    found.retain(|_, f| f.state != "none" || f.key_step);
    found
}

/// Which turn, endpoint and model wrote an answer line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub turn: u64,
    pub endpoint: String,
    pub model: String,
}

/// Where the `in` line `seq` of `chat` came from. `None` when that line is not
/// an `in` line, so a rating can only point at an answer.
pub fn origin_of(chat: &Path, seq: u64) -> Option<Origin> {
    let text = std::fs::read_to_string(chat).ok()?;
    text.lines()
        .filter_map(|raw| serde_json::from_str::<Value>(raw).ok())
        .find(|line| line["seq"] == seq)
        .filter(|line| line["kind"] == "in")
        .map(|line| Origin {
            turn: line["turn"].as_u64().unwrap_or_default(),
            endpoint: line["endpoint"].as_str().unwrap_or_default().to_owned(),
            model: line["model"].as_str().unwrap_or_default().to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatTurn, ChatWriter};
    use crate::testutil::TempDir;
    use serde_json::json;
    use time::macros::datetime;

    fn rating(answer_seq: u64, state: &str) -> Feedback {
        Feedback {
            answer_seq,
            state: state.to_owned(),
            tags: Vec::new(),
            key_step: false,
            note: String::new(),
            endpoint_id: "lab".to_owned(),
            model: "model-x".to_owned(),
            skills: Vec::new(),
            device_model: None,
        }
    }

    fn turn() -> ChatTurn<'static> {
        ChatTurn {
            ts: datetime!(2026-12-02 08:30:05.007 UTC),
            turn: 1,
            endpoint: "lab",
            model: "model-x",
        }
    }

    #[test]
    fn feedback_check_accepts_every_result_and_a_note_of_the_limit() {
        for state in [
            "resolved_full",
            "resolved_partial",
            "not_resolved",
            "off_topic",
        ] {
            let mut f = rating(1, state);
            f.note = "x".repeat(NOTE_MAX_CHARS);
            assert_eq!(f.check(), Ok(()), "{state}");
        }
        assert_eq!(rating(1, "none").check(), Ok(()));
    }

    #[test]
    fn feedback_check_gives_reasons_only_to_a_partial_or_failed_answer() {
        for state in ["resolved_partial", "not_resolved"] {
            let mut f = rating(1, state);
            f.tags = TAGS.iter().map(|t| (*t).to_owned()).collect();
            assert_eq!(f.check(), Ok(()), "{state}");
        }
        for state in ["resolved_full", "off_topic", "none"] {
            let mut f = rating(1, state);
            f.tags = vec!["inaccurate".to_owned()];
            assert_eq!(f.check(), Err(Invalid::Tags), "{state}");
        }
    }

    #[test]
    fn feedback_check_counts_characters_not_bytes() {
        let mut f = rating(1, "resolved_full");
        f.note = "好".repeat(NOTE_MAX_CHARS);
        assert_eq!(f.check(), Ok(()));
        f.note.push('好');
        assert_eq!(f.check(), Err(Invalid::Note));
    }

    #[test]
    fn feedback_check_refuses_what_is_outside_the_fixed_sets() {
        assert_eq!(rating(1, "maybe").check(), Err(Invalid::State));
        // The values of the first design are not accepted any more.
        for old in ["helpful", "not_helpful", "key_step"] {
            assert_eq!(rating(1, old).check(), Err(Invalid::State), "{old}");
        }
        let mut f = rating(1, "not_resolved");
        for old in ["bogus", "steps_right", "root_cause_right", "model_wrong"] {
            f.tags = vec![old.to_owned()];
            assert_eq!(f.check(), Err(Invalid::Tags), "{old}");
        }
        f.tags = vec!["too_vague".to_owned(), "too_vague".to_owned()];
        assert_eq!(f.check(), Err(Invalid::Tags), "a tag twice");
        f.tags.clear();
        f.note = "two
lines"
            .to_owned();
        assert_eq!(f.check(), Err(Invalid::Note), "a note is one line");
    }

    #[test]
    fn feedback_check_takes_the_note_away_with_the_result_but_not_the_key_step() {
        let mut f = rating(1, "none");
        f.note = "still here".to_owned();
        assert_eq!(f.check(), Err(Invalid::Note));
        f.note.clear();
        f.key_step = true;
        assert_eq!(f.check(), Ok(()), "a key step stands without a result");
    }

    #[test]
    fn feedback_body_writes_every_key_even_when_empty() {
        let body = rating(7, "resolved_full").body();

        assert_eq!(
            body,
            json!({
                "answer_seq": 7, "state": "resolved_full", "tags": [], "key_step": false,
                "note": "", "endpoint_id": "lab", "model": "model-x", "skills": [],
                "device_model": null,
            })
        );
    }

    #[test]
    fn feedback_latest_takes_the_last_line_of_an_answer_and_drops_a_taken_back_one() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let mut w = ChatWriter::open(&path).unwrap();
        w.append_out(&turn(), "p", &json!({"messages": []}), &[])
            .unwrap();
        w.append_feedback(&turn(), &rating(1, "not_resolved"), &[])
            .unwrap();
        let mut second = rating(1, "resolved_partial");
        second.note = "the fix".to_owned();
        w.append_feedback(&turn(), &second, &[]).unwrap();
        w.append_feedback(&turn(), &rating(4, "off_topic"), &[])
            .unwrap();
        w.append_feedback(&turn(), &rating(4, "none"), &[]).unwrap();

        let got = latest(&path);

        assert_eq!(got.len(), 1);
        assert_eq!(got[&1], second);
    }

    #[test]
    fn feedback_latest_keeps_a_key_step_without_a_result_and_ignores_old_values() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let mut w = ChatWriter::open(&path).unwrap();
        let mut only_key = rating(1, "none");
        only_key.key_step = true;
        w.append_feedback(&turn(), &only_key, &[]).unwrap();
        let old = json!({"v": 1, "seq": 1, "kind": "feedback", "body": {
            "answer_seq": 2, "state": "helpful", "tags": ["steps_right"], "note": "",
            "endpoint_id": "lab", "model": "m", "skills": [], "device_model": null,
        }});
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(&format!(
            "{old}
"
        ));
        std::fs::write(&path, text).unwrap();

        let got = latest(&path);

        assert_eq!(got.keys().copied().collect::<Vec<_>>(), vec![1]);
        assert!(got[&1].key_step);
    }

    #[test]
    fn feedback_latest_skips_lines_that_are_not_readable_feedback() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let good = serde_json::to_string(&json!({
            "v": 1, "seq": 0, "kind": "feedback", "body": rating(2, "resolved_full").body(),
        }))
        .unwrap();
        let text = format!(
            "{good}\nnot json\n{}\n{}\n",
            json!({"v": 1, "seq": 1, "kind": "note", "body": rating(3, "resolved_full").body()}),
            json!({"v": 1, "seq": 2, "kind": "feedback", "body": {"answer_seq": "x"}}),
        );
        std::fs::write(&path, text).unwrap();

        let got = latest(&path);

        assert_eq!(got.keys().copied().collect::<Vec<_>>(), vec![2]);
        assert_eq!(latest(&dir.path().join("missing.jsonl")).len(), 0);
    }

    #[test]
    fn feedback_origin_is_the_turn_endpoint_and_model_of_an_in_line_only() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let mut w = ChatWriter::open(&path).unwrap();
        w.append_out(&turn(), "p", &json!({"messages": []}), &[])
            .unwrap();
        w.append_in(&turn(), &json!({"content": []}), None, &[])
            .unwrap();

        assert_eq!(
            origin_of(&path, 1),
            Some(Origin {
                turn: 1,
                endpoint: "lab".into(),
                model: "model-x".into()
            })
        );
        assert_eq!(origin_of(&path, 0), None, "an out line is not an answer");
        assert_eq!(origin_of(&path, 9), None);
        assert_eq!(origin_of(&dir.path().join("missing.jsonl"), 1), None);
    }

    #[test]
    fn feedback_line_has_its_own_kind_and_the_seq_keeps_running() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let mut w = ChatWriter::open(&path).unwrap();
        let seq = w
            .append_feedback(&turn(), &rating(1, "resolved_full"), &[])
            .unwrap();
        let next = w
            .append_in(&turn(), &json!({"content": []}), None, &[])
            .unwrap();

        assert_eq!((seq, next), (0, 1));
        let first: Value = serde_json::from_str(
            std::fs::read_to_string(&path)
                .unwrap()
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(first["kind"], "feedback");
        assert_eq!(first["endpoint"], "lab");
        assert_eq!(first["body"]["state"], "resolved_full");
    }

    #[test]
    fn feedback_line_holding_a_credential_is_refused_and_writes_nothing() {
        let dir = TempDir::new();
        let path = dir.path().join("chat.jsonl");
        let mut w = ChatWriter::open(&path).unwrap();
        let mut f = rating(1, "resolved_full");
        f.note = "the password is hunter2-canary".to_owned();

        let refused = w.append_feedback(&turn(), &f, &["hunter2-canary"]);

        assert!(refused.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
        assert_eq!(w.next_seq(), 0);
    }
}
