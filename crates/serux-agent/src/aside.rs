//! What a `/aside` question may see of the main conversation (DESIGN.md 4.9.17
//! (f)): the round trips that are finished, and nothing after the last of them.
//! A call still in flight has no result yet, and a request that carries a
//! `tool_use` without its `tool_result` is not valid for the model.

use serde_json::Value;

/// How many leading lines of the record make up finished round trips: up to
/// and including the last answer that asks for no tool. Lines a rollback
/// folded (`skipped`, by `seq`) never end the prefix. 0 when nothing is finished.
pub fn finished_prefix(lines: &[String], skipped: &[(u64, u64)]) -> usize {
    let mut keep = 0;
    for (index, raw) in lines.iter().enumerate() {
        let Ok(line) = serde_json::from_str::<Value>(raw) else {
            break;
        };
        let seq = line["seq"].as_u64().unwrap_or(index as u64);
        if skipped.iter().any(|&(from, to)| (from..=to).contains(&seq)) {
            continue;
        }
        if line["kind"] == "in" && ends_the_turn(&line["body"]) {
            keep = index + 1;
        }
    }
    keep
}

/// An answer with text and no tool call.
fn ends_the_turn(body: &Value) -> bool {
    let blocks = body["content"].as_array().map_or(&[][..], Vec::as_slice);
    let has = |kind: &str| blocks.iter().any(|b| b["type"] == kind);
    has("text") && !has("tool_use")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(seq: u64, kind: &str, body: Value) -> String {
        json!({"v": 1, "seq": seq, "kind": kind, "body": body}).to_string()
    }
    fn user(seq: u64) -> String {
        line(
            seq,
            "out",
            json!({"messages": [{"role": "user", "content": []}]}),
        )
    }
    fn answer(seq: u64) -> String {
        line(
            seq,
            "in",
            json!({"content": [{"type": "text", "text": "ok"}]}),
        )
    }
    fn call(seq: u64) -> String {
        line(
            seq,
            "in",
            json!({"content": [{"type": "text", "text": "x"},
                {"type": "tool_use", "id": "a", "name": "read_terminal", "input": {}}]}),
        )
    }
    fn result(seq: u64) -> String {
        line(
            seq,
            "tool",
            json!({"call_id": "a", "content": "r", "is_error": false}),
        )
    }

    #[test]
    fn an_empty_record_has_nothing_finished() {
        assert_eq!(finished_prefix(&[], &[]), 0);
    }

    #[test]
    fn the_prefix_ends_after_the_last_answer_without_a_tool_call() {
        let l = [user(0), call(1), result(2), answer(3), user(4)];
        assert_eq!(finished_prefix(&l, &[]), 4);
    }

    #[test]
    fn a_turn_still_waiting_on_a_tool_is_left_out() {
        let l = [user(0), answer(1), user(2), call(3)];
        assert_eq!(finished_prefix(&l, &[]), 2);
    }

    #[test]
    fn a_first_turn_that_has_not_finished_leaves_nothing() {
        let l = [user(0), call(1)];
        assert_eq!(finished_prefix(&l, &[]), 0);
    }

    #[test]
    fn a_folded_answer_does_not_end_the_prefix() {
        let l = [user(0), answer(1), user(2), answer(3)];
        assert_eq!(finished_prefix(&l, &[(2, 3)]), 2);
    }

    #[test]
    fn an_unreadable_line_stops_the_scan() {
        let l = [user(0), answer(1), "not json".to_owned(), answer(3)];
        assert_eq!(finished_prefix(&l, &[]), 2);
    }
}
