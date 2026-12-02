//! Checkpoints of a conversation (T146, DESIGN.md 4.13.3, ADR-0030, RL-25).
//!
//! One small JSON file per checkpoint under `<conversation>/checkpoints/`. A
//! checkpoint holds counters only: where `chat.jsonl` stood, how many tool
//! results and device bytes there were. It never holds message text, so there
//! is nothing to leak (RL-03, RL-23). A rollback sets `skipped_through` on the
//! checkpoint; `chat.jsonl` is never rewritten.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use crate::conversation::CHAT_FILE;
use crate::json_file::write_json;
use crate::StoreError;

/// The sub-directory of a conversation.
pub const CHECKPOINTS_DIR: &str = "checkpoints";
/// Value of the `v` field.
pub const CHECKPOINT_VERSION: u32 = 1;
/// At most this many are kept per conversation (ADR-0030).
pub const MAX_CHECKPOINTS: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    UserMessage,
    PendingAction,
}

/// The file `checkpoints/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub v: u32,
    pub id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub turn: u64,
    pub reason: Reason,
    /// How many `chat.jsonl` lines existed: the `seq` of the first line that
    /// came after the checkpoint.
    pub message_count: u64,
    /// How many `tool` lines existed.
    pub tool_call_count: u64,
    /// Bytes sent to devices by AI actions so far.
    pub device_bytes_sent: u64,
    /// The `seq` of the last line a rollback to this checkpoint folded away.
    #[serde(default)]
    pub skipped_through: Option<u64>,
}

/// What a new checkpoint records.
#[derive(Debug, Clone, Copy)]
pub struct NewCheckpoint {
    pub created_at: OffsetDateTime,
    pub turn: u64,
    pub reason: Reason,
    pub message_count: u64,
    pub tool_call_count: u64,
    pub device_bytes_sent: u64,
}

/// What a rollback to one checkpoint would fold away (AC-182).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Impact {
    pub messages: u64,
    pub tool_calls: u64,
    pub device_bytes_sent: u64,
    pub pending_actions: u64,
}

/// A `seq` range of `chat.jsonl` that a rollback folded away, both ends included.
pub type SkippedRange = (u64, u64);

/// `cp-` and 1 to 12 digits: nothing else becomes a file name.
pub fn is_valid_id(id: &str) -> bool {
    id.strip_prefix("cp-")
        .is_some_and(|n| (1..=12).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

fn number_of(id: &str) -> u64 {
    id.strip_prefix("cp-")
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

pub fn checkpoints_dir(conversation: &Path) -> PathBuf {
    conversation.join(CHECKPOINTS_DIR)
}

fn file_of(conversation: &Path, id: &str) -> PathBuf {
    checkpoints_dir(conversation).join(format!("{id}.json"))
}

/// Write the next checkpoint and trim the oldest beyond `MAX_CHECKPOINTS`.
pub fn create(conversation: &Path, new: &NewCheckpoint) -> Result<Checkpoint, StoreError> {
    let dir = checkpoints_dir(conversation);
    std::fs::create_dir_all(&dir)?;
    let next = file_numbers(&dir).into_iter().max().unwrap_or(0) + 1;
    let checkpoint = Checkpoint {
        v: CHECKPOINT_VERSION,
        id: format!("cp-{next:06}"),
        created_at: new.created_at,
        turn: new.turn,
        reason: new.reason,
        message_count: new.message_count,
        tool_call_count: new.tool_call_count,
        device_bytes_sent: new.device_bytes_sent,
        skipped_through: None,
    };
    write_json(&file_of(conversation, &checkpoint.id), &checkpoint)?;
    trim(conversation);
    Ok(checkpoint)
}

/// The numbers of the files that are named like a checkpoint.
fn file_numbers(dir: &Path) -> Vec<u64> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?;
            is_valid_id(id).then(|| number_of(id))
        })
        .collect()
}

/// Delete the oldest beyond the limit. One that still folds lines goes last:
/// its `skipped_through` keeps those lines out of the next request. Best
/// effort: a file that cannot be deleted is left.
fn trim(conversation: &Path) {
    let all = list(conversation);
    let Some(extra) = all.len().checked_sub(MAX_CHECKPOINTS).filter(|n| *n > 0) else {
        return;
    };
    let (kept, plain): (Vec<_>, Vec<_>) = all.iter().partition(|c| c.skipped_through.is_some());
    for c in plain.into_iter().chain(kept).take(extra) {
        let _ = std::fs::remove_file(file_of(conversation, &c.id));
    }
}

/// All readable checkpoints, oldest first. A damaged file is left out.
pub fn list(conversation: &Path) -> Vec<Checkpoint> {
    let mut numbers = file_numbers(&checkpoints_dir(conversation));
    numbers.sort_unstable();
    numbers
        .into_iter()
        .filter_map(|n| read(conversation, &format!("cp-{n:06}")).ok())
        .collect()
}

pub fn read(conversation: &Path, id: &str) -> Result<Checkpoint, StoreError> {
    if !is_valid_id(id) {
        return Err(StoreError::InvalidInput("checkpoint id".to_owned()));
    }
    let text = match std::fs::read_to_string(file_of(conversation, id)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(StoreError::NotFound("checkpoint".to_owned()))
        }
        Err(e) => return Err(e.into()),
    };
    let bad = |why: &str| StoreError::InvalidDocument {
        file: format!("{id}.json"),
        why: why.to_owned(),
    };
    let found: Checkpoint = serde_json::from_str(&text).map_err(|e| bad(&e.to_string()))?;
    // The name and the content must agree, or a copied file would act as another id.
    if found.id != id || found.v > CHECKPOINT_VERSION {
        return Err(bad("id or version"));
    }
    Ok(found)
}

/// The folded ranges of all checkpoints.
pub fn skipped_ranges(all: &[Checkpoint]) -> Vec<SkippedRange> {
    all.iter()
        .filter_map(|c| Some((c.message_count, c.skipped_through?)))
        .filter(|(from, through)| from <= through)
        .collect()
}

/// A checkpoint that lies inside a range another one folded away.
pub fn is_skipped(all: &[Checkpoint], one: &Checkpoint) -> bool {
    all.iter().any(|c| {
        c.id != one.id
            && c.skipped_through
                .is_some_and(|t| c.message_count < one.message_count && one.message_count <= t)
    })
}

/// The lines of `chat.jsonl` as `(seq, kind, body)`. A line that is not JSON
/// is left out, as in the resume.
fn chat_lines(conversation: &Path) -> Vec<(u64, String, Value)> {
    let Ok(bytes) = std::fs::read(conversation.join(CHAT_FILE)) else {
        return Vec::new();
    };
    String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            let kind = v["kind"].as_str()?.to_owned();
            Some((v["seq"].as_u64()?, kind, v["body"].clone()))
        })
        .collect()
}

/// An `out` line that carries a new user message, not tool results only.
fn has_user_text(body: &Value) -> bool {
    body["messages"].as_array().is_some_and(|ms| {
        ms.iter().filter(|m| m["role"] == "user").any(|m| {
            m["content"]
                .as_array()
                .is_some_and(|bs| bs.iter().any(|b| b["type"] == "text"))
        })
    })
}

/// What a rollback to `id` would fold away. `device_bytes_now` and `pending`
/// come from the running app; the lines come from `chat.jsonl`.
pub fn impact(
    conversation: &Path,
    id: &str,
    device_bytes_now: u64,
    pending: u64,
) -> Result<Impact, StoreError> {
    Ok(measure(conversation, id, device_bytes_now, pending)?.0)
}

/// The impact and the last line of `chat.jsonl` that follows the checkpoint.
/// Lines an earlier rollback folded are not counted again.
fn measure(
    conversation: &Path,
    id: &str,
    device_bytes_now: u64,
    pending: u64,
) -> Result<(Impact, Option<u64>), StoreError> {
    let cp = read(conversation, id)?;
    let ranges = skipped_ranges(&list(conversation));
    let mut found = Impact {
        messages: 0,
        tool_calls: 0,
        device_bytes_sent: device_bytes_now.saturating_sub(cp.device_bytes_sent),
        pending_actions: pending,
    };
    let mut last = None;
    let after = chat_lines(conversation)
        .into_iter()
        .filter(|(seq, _, _)| *seq >= cp.message_count);
    for (seq, kind, body) in after {
        last = Some(seq);
        if ranges.iter().any(|(a, b)| (*a..=*b).contains(&seq)) {
            continue;
        }
        match kind.as_str() {
            "in" => found.messages += 1,
            "out" if has_user_text(&body) => found.messages += 1,
            "tool" => found.tool_calls += 1,
            _ => {}
        }
    }
    Ok((found, last))
}

/// Set `skipped_through` of `id` to the last line of `chat.jsonl` and return
/// the impact computed before the change. Nothing is set when no line follows.
pub fn mark_rolled_back(
    conversation: &Path,
    id: &str,
    device_bytes_now: u64,
    pending: u64,
) -> Result<Impact, StoreError> {
    let (found, last) = measure(conversation, id, device_bytes_now, pending)?;
    if let Some(through) = last {
        let mut cp = read(conversation, id)?;
        cp.skipped_through = Some(through);
        write_json(&file_of(conversation, id), &cp)?;
    }
    Ok(found)
}

/// Copy every checkpoint into another conversation directory (a fork keeps the
/// folds, or the folded lines would come back).
pub fn copy_all(from: &Path, to: &Path) -> Result<(), StoreError> {
    let all = list(from);
    if all.is_empty() || from == to {
        return Ok(());
    }
    std::fs::create_dir_all(checkpoints_dir(to))?;
    for cp in &all {
        write_json(&file_of(to, &cp.id), cp)?;
    }
    Ok(())
}

/// What a conversation has when it is opened again: the number of lines in
/// `chat.jsonl` and how many of them are `tool` lines.
pub fn chat_counts(conversation: &Path) -> (u64, u64) {
    let lines = chat_lines(conversation);
    let tools = lines.iter().filter(|(_, k, _)| k == "tool").count();
    (lines.len() as u64, tools as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use time::macros::datetime;

    fn new(count: u64, reason: Reason) -> NewCheckpoint {
        NewCheckpoint {
            created_at: datetime!(2026-11-27 08:00:00 UTC),
            turn: 1,
            reason,
            message_count: count,
            tool_call_count: 0,
            device_bytes_sent: 0,
        }
    }

    /// One `chat.jsonl` line of each kind the counts care about.
    fn line(seq: u64, kind: &str) -> String {
        let body = match kind {
            "user" => r#"{"messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}"#,
            "result" => {
                r#"{"messages":[{"role":"user","content":[{"type":"tool_result","content":"ok"}]}]}"#
            }
            "tool" => r#"{"call_id":"c1","content":"ok","is_error":false}"#,
            "feedback" => r#"{"answer_seq":1,"state":"helpful","tags":[],"note":""}"#,
            _ => r#"[{"type":"text","text":"a"}]"#,
        };
        let kind = match kind {
            "user" | "result" => "out",
            "tool" => "tool",
            "feedback" => "feedback",
            _ => "in",
        };
        format!(r#"{{"v":1,"seq":{seq},"kind":"{kind}","body":{body}}}"#)
    }

    fn chat(dir: &TempDir, kinds: &[&str]) {
        let text: String = kinds
            .iter()
            .enumerate()
            .map(|(i, k)| line(i as u64, k) + "\n")
            .collect();
        std::fs::write(dir.path().join(CHAT_FILE), text).unwrap();
    }

    #[test]
    fn checkpoint_ids_are_a_prefix_and_digits_only() {
        assert!(is_valid_id("cp-000001"));
        assert!(!is_valid_id("cp-"));
        assert!(!is_valid_id("cp-../x"));
        assert!(!is_valid_id("000001"));
        assert!(!is_valid_id("cp-1234567890123"));
    }

    #[test]
    fn checkpoint_a_new_one_has_the_documented_fields_and_the_next_id() {
        let dir = TempDir::new();

        let a = create(dir.path(), &new(0, Reason::UserMessage)).unwrap();
        let b = create(dir.path(), &new(4, Reason::PendingAction)).unwrap();

        assert_eq!((a.id.as_str(), b.id.as_str()), ("cp-000001", "cp-000002"));
        let text = std::fs::read_to_string(dir.path().join("checkpoints/cp-000002.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["v"], 1);
        assert_eq!(v["reason"], "pending_action");
        assert_eq!(v["message_count"], 4);
        assert_eq!(v["created_at"], "2026-11-27T08:00:00Z");
        assert!(v["skipped_through"].is_null());
        assert!(v.get("tool_call_count").is_some() && v.get("device_bytes_sent").is_some());
    }

    #[test]
    fn checkpoint_the_oldest_are_trimmed_beyond_fifty() {
        let dir = TempDir::new();
        for i in 0..52 {
            create(dir.path(), &new(i, Reason::UserMessage)).unwrap();
        }

        let all = list(dir.path());

        assert_eq!(all.len(), MAX_CHECKPOINTS);
        assert_eq!(all[0].id, "cp-000003");
        assert_eq!(all[49].id, "cp-000052");
    }

    #[test]
    fn checkpoint_trimming_keeps_one_that_still_folds_lines() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in"]);
        let first = create(dir.path(), &new(0, Reason::UserMessage)).unwrap();
        mark_rolled_back(dir.path(), &first.id, 0, 0).unwrap();
        for i in 0..50 {
            create(dir.path(), &new(2 + i, Reason::UserMessage)).unwrap();
        }

        let all = list(dir.path());

        assert_eq!(all.len(), MAX_CHECKPOINTS);
        assert!(all.iter().any(|c| c.id == first.id));
        assert!(!all.iter().any(|c| c.id == "cp-000002"));
    }

    #[test]
    fn checkpoint_a_missing_directory_and_a_damaged_file_give_what_can_be_read() {
        let dir = TempDir::new();
        assert!(list(dir.path()).is_empty());

        create(dir.path(), &new(0, Reason::UserMessage)).unwrap();
        std::fs::write(dir.path().join("checkpoints/cp-000009.json"), "{oops").unwrap();

        assert_eq!(list(dir.path()).len(), 1);
        assert!(read(dir.path(), "cp-000009").is_err());
        assert!(read(dir.path(), "../chat").is_err());
    }

    #[test]
    fn checkpoint_impact_does_not_count_feedback_lines() {
        let dir = TempDir::new();
        chat(
            &dir,
            &["user", "in", "feedback", "feedback", "user", "in", "tool"],
        );
        let cp = create(dir.path(), &new(0, Reason::UserMessage)).unwrap();

        let got = impact(dir.path(), &cp.id, 0, 0).unwrap();

        assert_eq!((got.messages, got.tool_calls), (4, 1));
    }

    #[test]
    fn checkpoint_impact_counts_what_follows_it() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in", "tool", "result", "in", "user", "in"]);
        let cp = create(dir.path(), &new(5, Reason::UserMessage)).unwrap();
        let early = create(dir.path(), &new(2, Reason::PendingAction)).unwrap();

        let last = impact(dir.path(), &cp.id, 70, 1).unwrap();
        let from_tool = impact(dir.path(), &early.id, 70, 0).unwrap();

        assert_eq!((last.messages, last.tool_calls), (2, 0));
        assert_eq!((from_tool.messages, from_tool.tool_calls), (3, 1));
        assert_eq!((last.device_bytes_sent, last.pending_actions), (70, 1));
    }

    #[test]
    fn checkpoint_device_bytes_are_the_difference_to_the_checkpoint() {
        let dir = TempDir::new();
        chat(&dir, &["user"]);
        let mut n = new(0, Reason::UserMessage);
        n.device_bytes_sent = 30;
        let cp = create(dir.path(), &n).unwrap();

        assert_eq!(
            impact(dir.path(), &cp.id, 100, 0)
                .unwrap()
                .device_bytes_sent,
            70
        );
        assert_eq!(
            impact(dir.path(), &cp.id, 10, 0).unwrap().device_bytes_sent,
            0
        );
    }

    #[test]
    fn checkpoint_rollback_marks_the_last_line_and_never_rewrites_the_chat() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in", "user", "in"]);
        let before = std::fs::read(dir.path().join(CHAT_FILE)).unwrap();
        let cp = create(dir.path(), &new(2, Reason::UserMessage)).unwrap();

        let done = mark_rolled_back(dir.path(), &cp.id, 0, 0).unwrap();

        assert_eq!(done.messages, 2);
        assert_eq!(read(dir.path(), &cp.id).unwrap().skipped_through, Some(3));
        assert_eq!(std::fs::read(dir.path().join(CHAT_FILE)).unwrap(), before);
        assert_eq!(skipped_ranges(&list(dir.path())), vec![(2, 3)]);
    }

    #[test]
    fn checkpoint_a_second_rollback_does_not_count_lines_already_folded() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in", "user", "in"]);
        let cp = create(dir.path(), &new(2, Reason::UserMessage)).unwrap();
        mark_rolled_back(dir.path(), &cp.id, 0, 0).unwrap();
        chat(&dir, &["user", "in", "user", "in", "user", "in"]);
        let later = create(dir.path(), &new(4, Reason::UserMessage)).unwrap();

        let again = impact(dir.path(), &later.id, 0, 0).unwrap();

        assert_eq!(again.messages, 2);
    }

    #[test]
    fn checkpoint_with_no_line_after_it_nothing_is_marked() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in"]);
        let cp = create(dir.path(), &new(2, Reason::UserMessage)).unwrap();

        let done = mark_rolled_back(dir.path(), &cp.id, 0, 0).unwrap();

        assert_eq!(done.messages, 0);
        assert_eq!(read(dir.path(), &cp.id).unwrap().skipped_through, None);
    }

    #[test]
    fn checkpoint_one_inside_a_folded_range_is_skipped() {
        let dir = TempDir::new();
        chat(&dir, &["user", "in", "user", "in"]);
        let a = create(dir.path(), &new(0, Reason::UserMessage)).unwrap();
        let b = create(dir.path(), &new(2, Reason::UserMessage)).unwrap();
        mark_rolled_back(dir.path(), &a.id, 0, 0).unwrap();

        let all = list(dir.path());

        assert!(!is_skipped(&all, &all[0]));
        assert!(is_skipped(&all, &all[1]));
        assert_eq!(b.id, all[1].id);
    }

    #[test]
    fn checkpoint_a_fork_takes_the_checkpoints_along() {
        let from = TempDir::new();
        let to = TempDir::new();
        create(from.path(), &new(0, Reason::UserMessage)).unwrap();

        copy_all(from.path(), to.path()).unwrap();
        copy_all(to.path(), to.path()).unwrap();

        assert_eq!(list(to.path()).len(), 1);
    }

    #[test]
    fn checkpoint_chat_counts_give_lines_and_tool_lines() {
        let dir = TempDir::new();
        assert_eq!(chat_counts(dir.path()), (0, 0));
        chat(&dir, &["user", "in", "tool", "tool"]);

        assert_eq!(chat_counts(dir.path()), (4, 2));
    }
}
