//! `rebuild` against recorded `chat.jsonl` fixtures (T73, DESIGN.md 4.9.13).
//! No file access except `include_str!` of sanitized fixtures.

use proptest::prelude::*;
use serde_json::json;
use serux_llm::{ContentBlock, RedactError, Redactor, Role, WireMessage};

use crate::events::{Item, ToolState};
use crate::ports::Protocol;
use crate::reduce::STOPPED_TOOL_TEXT;
use crate::resume::{rebuild, rebuild_skipping, ResumeError, Target};

const TEXT_AND_TOOLS: &str =
    include_str!("../../../tests/fixtures/conversations/text-and-tools.jsonl");
const STOPPED: &str = include_str!("../../../tests/fixtures/conversations/stopped-turn.jsonl");
const BAD_LINE: &str = include_str!("../../../tests/fixtures/conversations/bad-line.jsonl");
const SEQ_GAP: &str = include_str!("../../../tests/fixtures/conversations/seq-gap.jsonl");
const COMPACTION: &str = include_str!("../../../tests/fixtures/conversations/compaction.jsonl");

struct Identity;
impl Redactor for Identity {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        Ok(raw.to_owned())
    }
}

struct Failing;
impl Redactor for Failing {
    fn redact(&self, _: &str) -> Result<String, RedactError> {
        Err(RedactError("injected".into()))
    }
}

fn anthropic(tokens: u64) -> Target {
    Target {
        protocol: Protocol::Anthropic,
        context_tokens: tokens,
    }
}

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

fn texts(m: &WireMessage) -> Vec<&str> {
    m.blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn resume_rebuild_text_and_two_tool_calls_become_the_history_the_live_loop_makes() {
    let r = rebuild(&lines(TEXT_AND_TOOLS), &anthropic(200_000), &Identity).unwrap();

    let roles: Vec<Role> = r.history.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        [
            Role::User,
            Role::Assistant,
            Role::User,
            Role::Assistant,
            Role::User,
            Role::Assistant
        ]
    );
    assert_eq!(r.history[1].blocks.len(), 3, "text and two calls");
    let results = &r.history[2].blocks;
    assert!(matches!(
        &results[0],
        ContentBlock::ToolResult { id, is_error: true, .. } if id == "t1"
    ));
    assert!(matches!(
        &results[1],
        ContentBlock::ToolResult { id, .. } if id == "t2"
    ));
    assert_eq!(r.stopped_at, None);
    assert_eq!(r.valid_lines, 8);
    assert_eq!(r.last_endpoint.as_deref(), Some("lab"));
    assert_eq!(r.dropped_turns, 0);
}

#[test]
fn resume_rebuild_items_show_what_the_person_typed_not_the_context_block() {
    let r = rebuild(&lines(TEXT_AND_TOOLS), &anthropic(200_000), &Identity).unwrap();

    let users: Vec<&str> = r
        .items
        .iter()
        .filter_map(|i| match i {
            Item::User { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        users,
        ["why does boot stop at stage 2?", "thanks, what next?"]
    );
    let ids: Vec<u64> = r.items.iter().map(Item::id).collect();
    assert_eq!(ids, (1..=ids.len() as u64).collect::<Vec<_>>());
}

#[test]
fn resume_rebuild_a_stopped_turn_gets_the_fixed_result_for_every_open_call() {
    let r = rebuild(&lines(STOPPED), &anthropic(200_000), &Identity).unwrap();

    assert_eq!(r.history.len(), 3);
    match &r.history[2].blocks[0] {
        ContentBlock::ToolResult {
            content, is_error, ..
        } => {
            assert_eq!(content.as_str(), STOPPED_TOOL_TEXT);
            assert!(is_error);
        }
        other => panic!("{other:?}"),
    }
    assert!(r.items.iter().any(|i| matches!(
        i,
        Item::ToolCall {
            state: ToolState::Failed,
            ..
        }
    )));
}

#[test]
fn resume_rebuild_a_stopped_question_gets_the_text_of_a_stopped_question() {
    // An `ask_user` call with no recorded result: the card was open when the
    // turn was stopped (DESIGN.md 4.9.16).
    let out = r#"{"v":1,"seq":0,"ts":"2026-12-02T10:00:00.000Z","turn":1,"kind":"out","endpoint":"lab","model":"model-x","prompt_version":"0.3.1-2","body":{"messages":[{"role":"user","content":[{"type":"text","text":"which port?"}]}]}}"#;
    let call = r#"{"v":1,"seq":1,"ts":"2026-12-02T10:00:01.000Z","turn":1,"kind":"in","endpoint":"lab","model":"model-x","body":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"ask_user","input":{"questions":[{"question":"Which port?","kind":"text"}]}}]},"usage":null}"#;

    let r = rebuild(&[out, call], &anthropic(200_000), &Identity).unwrap();

    match &r.history[2].blocks[0] {
        ContentBlock::ToolResult {
            content, is_error, ..
        } => {
            assert_eq!(content.as_str(), crate::question::STOPPED_QUESTION_TEXT);
            assert!(is_error);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn resume_rebuild_a_tool_card_carries_the_text_the_model_got_back() {
    let r = rebuild(&lines(STOPPED), &anthropic(200_000), &Identity).unwrap();
    let card = r.items.iter().find_map(|i| match i {
        Item::ToolCall { result, .. } => Some(result.clone()),
        _ => None,
    });
    assert_eq!(card.as_deref(), Some(STOPPED_TOOL_TEXT));
    let stored = rebuild(&lines(TEXT_AND_TOOLS), &anthropic(200_000), &Identity).unwrap();
    let results: Vec<String> = stored
        .items
        .iter()
        .filter_map(|i| match i {
            Item::ToolCall { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect();
    assert!(!results.is_empty() && results.iter().all(|r| !r.is_empty()));
}

#[test]
fn resume_rebuild_stops_at_a_cut_line_and_says_which_one() {
    let r = rebuild(&lines(BAD_LINE), &anthropic(200_000), &Identity).unwrap();

    assert_eq!(r.stopped_at, Some(3));
    assert_eq!(r.valid_lines, 2);
    assert_eq!(r.history.len(), 2, "nothing after the bad line is read");
    assert_eq!(texts(&r.history[1]), ["first answer"]);
}

#[test]
fn resume_rebuild_a_seq_gap_stops_like_a_bad_line() {
    let r = rebuild(&lines(SEQ_GAP), &anthropic(200_000), &Identity).unwrap();

    assert_eq!((r.stopped_at, r.valid_lines), (Some(3), 2));
}

#[test]
fn resume_rebuild_unknown_version_or_kind_is_a_bad_line() {
    let v2 = r#"{"v":2,"seq":0,"kind":"out","body":{}}"#;
    let weird = r#"{"v":1,"seq":0,"kind":"mystery","body":{}}"#;

    for line in [v2, weird] {
        let r = rebuild(&[line], &anthropic(1000), &Identity).unwrap();
        assert_eq!(r.stopped_at, Some(1), "{line}");
    }
}

#[test]
fn resume_rebuild_blank_lines_from_a_crash_are_skipped_without_breaking_seq() {
    let mut all = lines(BAD_LINE);
    all.truncate(2);
    all.insert(1, "");

    let r = rebuild(&all, &anthropic(200_000), &Identity).unwrap();

    assert_eq!(r.stopped_at, None);
    assert_eq!(r.history.len(), 2);
}

#[test]
fn resume_rebuild_a_compaction_block_blocks_a_cross_protocol_resume_only() {
    let same = rebuild(&lines(COMPACTION), &anthropic(200_000), &Identity).unwrap();
    assert_eq!(same.dropped_blocks, 1);
    assert_eq!(texts(&same.history[1]), ["ok"]);

    let other = Target {
        protocol: Protocol::OpenAi,
        context_tokens: 200_000,
    };
    assert!(matches!(
        rebuild(&lines(COMPACTION), &other, &Identity),
        Err(ResumeError::NotPortable)
    ));
}

const THINKING: &str = concat!(
    r#"{"v":1,"seq":0,"ts":"2026-12-05T10:00:00.000Z","turn":1,"kind":"out","endpoint":"lab","model":"model-x","prompt_version":"0.3.1-4","body":{"messages":[{"role":"user","content":[{"type":"text","text":"why"}]}]}}"#,
    "
",
    r#"{"v":1,"seq":1,"ts":"2026-12-05T10:00:01.000Z","turn":1,"kind":"in","endpoint":"lab","model":"model-x","body":{"role":"assistant","content":[{"type":"thinking","text":"look at the log first"},{"type":"text","text":"done"}]},"usage":null}"#,
);

// Maintainer 2026-12-05: the thinking was gone after a resume. It is shown again, and it is
// never part of what is sent to the model (no signature was kept).
#[test]
fn resume_rebuild_a_thinking_block_comes_back_as_an_item_and_not_as_history() {
    let r = rebuild(&lines(THINKING), &anthropic(200_000), &Identity).unwrap();

    assert_eq!(r.dropped_blocks, 0, "it is known, not dropped");
    assert_eq!(r.history.len(), 2, "the user message and the answer");
    assert_eq!(texts(&r.history[1]), ["done"]);
    assert_eq!(r.history[1].blocks.len(), 1, "no thinking on the wire");
    let kinds: Vec<&str> = r
        .items
        .iter()
        .map(|i| match i {
            Item::User { .. } => "user",
            Item::Reasoning { .. } => "reasoning",
            Item::Assistant { .. } => "assistant",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["user", "reasoning", "assistant"]);
    assert!(
        r.items.iter().any(|i| matches!(i,
        Item::Reasoning { summary, interrupted: false, .. } if summary == "look at the log first"))
    );
}

#[test]
fn resume_rebuild_cross_protocol_keeps_text_and_tool_round_trips() {
    let other = Target {
        protocol: Protocol::OpenAi,
        context_tokens: 200_000,
    };

    let r = rebuild(&lines(TEXT_AND_TOOLS), &other, &Identity).unwrap();

    assert_eq!(r.history.len(), 6);
    assert_eq!(r.dropped_blocks, 0);
}

fn long_conversation(turns: usize, bytes_each: usize) -> Vec<String> {
    let filler = "x".repeat(bytes_each);
    let mut out = Vec::new();
    for t in 0..turns {
        let q =
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": filler}]}]});
        let a = json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]});
        for (kind, body) in [("out", q), ("in", a)] {
            let seq = out.len();
            out.push(
                json!({"v":1,"seq":seq,"ts":"t","turn":t+1,"kind":kind,"endpoint":"e","model":"m","body":body})
                    .to_string(),
            );
        }
    }
    out
}

#[test]
fn resume_rebuild_the_budget_cuts_whole_turns_from_the_oldest_and_counts_them() {
    // Each turn holds 300 + 2 bytes; ten turns are 3020 bytes = 1007 tokens.
    let owned = long_conversation(10, 300);
    let all: Vec<&str> = owned.iter().map(String::as_str).collect();

    // Half of 2014 is 1007: exactly at the limit stays.
    let at = rebuild(&all, &anthropic(2014), &Identity).unwrap();
    assert_eq!(at.dropped_turns, 0);
    assert_eq!(at.used_tokens, 1007);

    // One token less of room (half of 2012 is 1006): the oldest turn goes.
    let over = rebuild(&all, &anthropic(2012), &Identity).unwrap();
    assert_eq!(over.dropped_turns, 1);
    assert_eq!(over.history.len(), 18);
    assert_eq!(
        over.items
            .iter()
            .filter(|i| matches!(i, Item::User { .. }))
            .count(),
        10
    );

    // A window far too small keeps the newest turn.
    let tiny = rebuild(&all, &anthropic(10), &Identity).unwrap();
    assert_eq!(tiny.dropped_turns, 9);
    assert_eq!(tiny.history.len(), 2);
}

#[test]
fn resume_rebuild_a_failing_redactor_returns_an_error_and_no_history() {
    let out = rebuild(&lines(TEXT_AND_TOOLS), &anthropic(200_000), &Failing);

    assert!(matches!(out, Err(ResumeError::Redaction(_))));
}

#[test]
fn resume_rebuild_redacting_again_changes_old_text_but_not_placeholders() {
    use crate::redact::{CustomMap, RedactorConfig, TextRedactor};
    use serux_llm::Redactor as _;
    use zeroize::Zeroizing;

    let lines_in = [
        json!({"v":1,"seq":0,"ts":"t","turn":1,"kind":"out","endpoint":"e","model":"m",
               "body":{"messages":[{"role":"user","content":[{"type":"text","text":"key <REDACTED:credential> for Falcon"}]}]}}).to_string(),
    ];
    let all: Vec<&str> = lines_in.iter().map(String::as_str).collect();
    let config = RedactorConfig {
        custom_words: vec!["Falcon".to_owned()],
        ..RedactorConfig::default()
    };
    let redactor = TextRedactor::new(
        vec![Zeroizing::new("S3cr3t-Canary-9f3a".to_owned())],
        config,
        CustomMap::new(),
    )
    .unwrap();

    let r = rebuild(&all, &anthropic(200_000), &redactor).unwrap();

    let got = texts(&r.history[0])[0].to_owned();
    assert!(got.contains("<REDACTED:credential>"), "{got}");
    assert!(
        !got.contains("Falcon"),
        "a word added since then applies: {got}"
    );
    assert_eq!(redactor.redact(&got).unwrap(), got, "idempotent");
}

/// Every call has its result in the next message; roles alternate where the
/// live loop would have them alternate.
fn calls_are_answered(history: &[WireMessage]) -> bool {
    history.iter().enumerate().all(|(i, m)| {
        let ids: Vec<&str> = m
            .blocks
            .iter()
            .filter_map(|b| match b {
                ContentBlock::ToolCall { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        if ids.is_empty() {
            return true;
        }
        let Some(next) = history.get(i + 1) else {
            return false;
        };
        let answered: Vec<&str> = next
            .blocks
            .iter()
            .filter_map(|b| match b {
                ContentBlock::ToolResult { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        next.role == Role::User && answered == ids
    })
}

fn line(seq: u64, ts: &str, kind: &str, body: serde_json::Value) -> String {
    json!({
        "v": 1, "seq": seq, "ts": ts, "turn": 1, "kind": kind,
        "endpoint": "lab", "model": "model-x", "body": body,
    })
    .to_string()
}

/// 2026-11-22T10:00:00Z in milliseconds since the epoch.
const T0_MS: i64 = 1_795_341_600_000;

#[test]
fn resume_rebuild_items_carry_the_time_their_line_was_written() {
    let out = line(
        0,
        "2026-11-22T10:00:00.000Z",
        "out",
        json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "hello"}]}]}),
    );
    let reply = line(
        1,
        "2026-11-22T10:00:05.250Z",
        "in",
        json!({"role": "assistant", "content": [{"type": "text", "text": "hi"}]}),
    );

    let r = rebuild(
        &[out.as_str(), reply.as_str()],
        &anthropic(200_000),
        &Identity,
    )
    .unwrap();

    let user = r
        .items
        .iter()
        .find(|i| matches!(i, Item::User { .. }))
        .unwrap();
    let assistant = r
        .items
        .iter()
        .find(|i| matches!(i, Item::Assistant { .. }))
        .unwrap();
    assert_eq!(r.times.get(&user.id()), Some(&T0_MS));
    assert_eq!(r.times.get(&assistant.id()), Some(&(T0_MS + 5_250)));
}

#[test]
fn resume_rebuild_a_line_with_an_unreadable_time_still_gives_its_items_without_one() {
    let out = line(
        0,
        "yesterday-ish",
        "out",
        json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "hello"}]}]}),
    );

    let r = rebuild(&[out.as_str()], &anthropic(200_000), &Identity).unwrap();

    assert_eq!(r.items.len(), 1);
    assert!(r.times.is_empty());
}

#[test]
fn resume_parse_ts_reads_the_format_the_chat_log_writes_and_nothing_else() {
    use crate::resume::parse_ts_ms;
    assert_eq!(parse_ts_ms("1970-01-01T00:00:00.000Z"), Some(0));
    assert_eq!(parse_ts_ms("1970-01-01T00:00:01.007Z"), Some(1_007));
    assert_eq!(parse_ts_ms("2026-11-22T10:00:00.000Z"), Some(T0_MS));
    // A leap day, and the day after a leap year's end.
    assert_eq!(
        parse_ts_ms("2024-02-29T00:00:00.000Z"),
        Some(19_782 * 86_400_000)
    );
    for bad in [
        "",
        "2026-11-22",
        "2026-11-22T10:00:00Z",
        "2026-13-22T10:00:00.000Z",
        "2026-11-32T10:00:00.000Z",
        "2026-11-22T25:00:00.000Z",
        "2026-11-22T10:00:00.000+08:00",
        "not a time at all, but long enough",
    ] {
        assert_eq!(parse_ts_ms(bad), None, "{bad:?}");
    }
}

proptest! {
    #[test]
    fn resume_rebuild_invariants_hold_at_any_cut_and_after_any_bad_line(
        cut in 0usize..=8,
        bad in proptest::option::of(0usize..8),
    ) {
        let mut all: Vec<String> = lines(TEXT_AND_TOOLS).iter().map(|s| (*s).to_owned()).collect();
        all.truncate(cut);
        if let Some(i) = bad.filter(|i| *i < all.len()) {
            all[i] = "{broken".to_owned();
        }
        let refs: Vec<&str> = all.iter().map(String::as_str).collect();

        let r = rebuild(&refs, &anthropic(200_000), &Identity).unwrap();

        prop_assert!(calls_are_answered(&r.history), "{:?}", r.history);
        prop_assert_eq!(r.stopped_at.is_some(), bad.is_some_and(|i| i < all.len()));
        prop_assert!(r.valid_lines <= all.len());
    }
}

#[test]
fn resume_checkpoint_skipped_lines_are_not_in_the_history_or_the_items() {
    let all = rebuild(&lines(TEXT_AND_TOOLS), &anthropic(200_000), &Identity).unwrap();

    let r = rebuild_skipping(
        &lines(TEXT_AND_TOOLS),
        &anthropic(200_000),
        &Identity,
        &[(6, 7)],
    )
    .unwrap();

    assert_eq!(all.history.len(), 6);
    assert_eq!(r.history.len(), 4);
    assert_eq!(r.items.len(), all.items.len() - 2);
    assert!(!format!("{:?}", r.history).contains("thanks, what next?"));
    assert_eq!(r.valid_lines, 8, "the lines are still read and checked");
    assert_eq!(r.stopped_at, None);
}

#[test]
fn resume_checkpoint_skipping_everything_leaves_an_empty_history() {
    let r = rebuild_skipping(
        &lines(TEXT_AND_TOOLS),
        &anthropic(200_000),
        &Identity,
        &[(0, 3), (4, 7)],
    )
    .unwrap();

    assert!(r.history.is_empty() && r.items.is_empty());
}

#[test]
fn resume_checkpoint_a_skipped_line_with_a_bad_sequence_still_stops_the_read() {
    let mut l = lines(TEXT_AND_TOOLS);
    l[2] = l[3];

    let r = rebuild_skipping(&l, &anthropic(200_000), &Identity, &[(2, 3)]).unwrap();

    assert_eq!(r.stopped_at, Some(3));
}

// --- the note of a permission mode switch (T141, DESIGN.md 4.13.3) ----------------

fn chat_line(seq: u64, kind: &str, body: serde_json::Value) -> String {
    json!({
        "v": 1, "seq": seq, "ts": "2026-11-27T10:00:00.000Z", "turn": 1, "kind": kind,
        "endpoint": "lab", "model": "model-x", "body": body,
    })
    .to_string()
}

fn user_line(seq: u64, text: &str) -> String {
    chat_line(
        seq,
        "out",
        json!({"messages": [{"role": "user", "content": [{"type": "text", "text": text}]}]}),
    )
}

fn answer_line(seq: u64) -> String {
    chat_line(
        seq,
        "in",
        json!({"role": "assistant", "content": [{"type": "text", "text": "ok"}]}),
    )
}

fn mode_note(seq: u64, to: &str) -> String {
    chat_line(
        seq,
        "note",
        json!({"what": "mode_changed", "from": "ask", "to": to, "scope": "session"}),
    )
}

fn rebuilt(owned: &[String]) -> crate::resume::Rebuilt {
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    rebuild(&refs, &anthropic(200_000), &Identity).unwrap()
}

#[test]
fn resume_mode_note_puts_the_notice_in_front_of_the_next_user_message() {
    let l = [
        user_line(0, "first"),
        answer_line(1),
        mode_note(2, "observe"),
        user_line(3, "second"),
        answer_line(4),
    ];
    let r = rebuilt(&l);
    assert_eq!(r.history.len(), 4);
    let parts = texts(&r.history[2]);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0], crate::prompt::mode_notice("observe").unwrap());
    assert_eq!(parts[1], "second");
    // The window still shows what the person typed, and no extra item.
    let shown: Vec<&str> = r
        .items
        .iter()
        .filter_map(|i| match i {
            Item::User { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["first", "second"]);
    assert!(r.mode_notices.is_empty());
}

#[test]
fn resume_mode_note_after_the_last_message_waits_for_the_next_one() {
    let l = [user_line(0, "first"), answer_line(1), mode_note(2, "auto")];
    let r = rebuilt(&l);
    assert_eq!(r.history.len(), 2);
    assert_eq!(r.mode_notices, ["auto"]);
    assert!(r.stopped_at.is_none());
}

#[test]
fn resume_a_note_this_code_does_not_know_is_skipped_not_a_bad_line() {
    let l = [
        user_line(0, "first"),
        chat_line(1, "note", json!({"what": "from_the_future", "x": 1})),
        mode_note(2, "yolo"),
        answer_line(3),
    ];
    let r = rebuilt(&l);
    assert!(r.stopped_at.is_none());
    assert_eq!(r.valid_lines, 4);
    assert_eq!(r.history.len(), 2);
    assert!(r.mode_notices.is_empty());
}

#[test]
fn resume_a_rolled_back_mode_note_is_left_out_with_its_lines() {
    let l = [
        user_line(0, "first"),
        answer_line(1),
        mode_note(2, "observe"),
        user_line(3, "second"),
    ];
    let refs: Vec<&str> = l.iter().map(String::as_str).collect();
    let r = rebuild_skipping(&refs, &anthropic(200_000), &Identity, &[(2, 3)]).unwrap();
    assert_eq!(r.history.len(), 2);
    assert!(r.mode_notices.is_empty());
}

#[test]
fn resume_rebuild_an_image_placeholder_is_one_fixed_sentence_and_no_pixels() {
    let out = json!({
        "v": 1, "seq": 0, "ts": "t", "turn": 1, "kind": "out",
        "endpoint": "main", "model": "m1",
        "body": {"messages": [{"role": "user", "content": [
            {"type": "text", "text": "what is this"},
            {"kind": "image", "id": "tok", "media_type": "image/png", "bytes": 8, "sha256": "ab"}
        ]}]}
    })
    .to_string();
    let answer = json!({
        "v": 1, "seq": 1, "ts": "t", "turn": 1, "kind": "in",
        "endpoint": "main", "model": "m1",
        "body": {"role": "assistant", "content": [{"type": "text", "text": "a picture"}]}
    })
    .to_string();
    for target in [
        anthropic(200_000),
        Target {
            protocol: Protocol::OpenAi,
            context_tokens: 200_000,
        },
    ] {
        let r = rebuild(&[out.as_str(), answer.as_str()], &target, &Identity).unwrap();
        let user = &r.history[0];
        assert!(user
            .blocks
            .iter()
            .all(|b| !matches!(b, ContentBlock::Image(_))));
        assert_eq!(texts(user), ["what is this", crate::resume::IMAGE_NOT_KEPT]);
        let Item::User { refs, .. } = &r.items[0] else {
            panic!("no user item");
        };
        assert_eq!(refs.len(), 1);
    }
}

#[test]
fn resume_rebuild_a_stored_pdf_result_is_one_fixed_sentence_and_no_text() {
    let call = chat_line(
        1,
        "in",
        json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": "p1", "name": "read_pdf", "input": {"token": "pdf-a1"}}]}),
    );
    let stored = chat_line(
        2,
        "tool",
        json!({
            "call_id": "p1",
            "content": crate::resume::PDF_NOT_KEPT,
            "is_error": false,
            "kind": "pdf_text",
            "sha256": "ab",
            "pages": "1-2",
            "bytes": 4096,
        }),
    );
    let l = [user_line(0, "read it"), call, stored, answer_line(3)];

    let r = rebuilt(&l);

    let results: Vec<&str> = r
        .history
        .iter()
        .flat_map(|m| &m.blocks)
        .filter_map(|b| match b {
            ContentBlock::ToolResult { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(results, [crate::resume::PDF_NOT_KEPT]);
}

fn pdf_images_note(seq: u64, call_id: &str) -> String {
    chat_line(
        seq,
        "note",
        json!({"what": "pdf_page_image", "call_id": call_id, "pages": [
            {"name": "page-2.png", "sha256": "ab", "bytes": 42}]}),
    )
}

fn pdf_result_line(seq: u64) -> String {
    chat_line(
        seq,
        "tool",
        json!({"call_id": "p1", "content": crate::resume::PDF_NOT_KEPT, "is_error": false,
               "kind": "pdf_text", "sha256": "ab", "pages": "2", "bytes": 10}),
    )
}

fn pdf_call_line(seq: u64) -> String {
    chat_line(
        seq,
        "in",
        json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": "p1", "name": "read_pdf",
             "input": {"token": "pdf-a1", "render": true}}]}),
    )
}

#[test]
fn resume_rebuild_page_images_of_a_pdf_read_are_one_fixed_sentence_and_no_pixels() {
    let l = [
        user_line(0, "read it"),
        pdf_call_line(1),
        pdf_images_note(2, "p1"),
        pdf_result_line(3),
        answer_line(4),
    ];

    let r = rebuilt(&l);

    let results: Vec<&str> = r
        .history
        .iter()
        .flat_map(|m| &m.blocks)
        .filter_map(|b| match b {
            ContentBlock::ToolResult { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(results, [crate::resume::PDF_IMAGES_NOT_KEPT]);
    let images = r
        .history
        .iter()
        .flat_map(|m| &m.blocks)
        .filter(|b| matches!(b, ContentBlock::Image(_)))
        .count();
    assert_eq!(images, 0);
}

#[test]
fn resume_rebuild_a_pdf_read_without_images_keeps_the_one_sentence() {
    let l = [
        user_line(0, "read it"),
        pdf_call_line(1),
        pdf_result_line(2),
        answer_line(3),
    ];

    let r = rebuilt(&l);

    let first = r
        .history
        .iter()
        .flat_map(|m| &m.blocks)
        .find_map(|b| match b {
            ContentBlock::ToolResult { content, .. } => Some(content.as_str().to_owned()),
            _ => None,
        });
    assert_eq!(first.as_deref(), Some(crate::resume::PDF_NOT_KEPT));
}

// Answer feedback rows (T159, DESIGN.md 4.13.4): their own `kind`, never part of the model's history.

fn user_out(seq: u64, text: &str) -> String {
    let body = json!({"messages": [{"role": "user", "content": [{"type": "text", "text": text}]}]});
    chat_line(seq, "out", body)
}

fn answer_in(seq: u64, text: &str) -> String {
    chat_line(
        seq,
        "in",
        json!({"role": "assistant", "content": [{"type": "text", "text": text}]}),
    )
}

fn feedback_row(seq: u64, answer_seq: u64) -> String {
    let body = json!({
        "answer_seq": answer_seq, "state": "helpful", "tags": ["steps_right"],
        "note": "canary note", "endpoint_id": "lab", "model": "model-x",
        "skills": [], "device_model": null,
    });
    chat_line(seq, "feedback", body)
}

#[test]
fn resume_rebuild_a_feedback_row_changes_neither_history_nor_items() {
    let with = [
        user_out(0, "hi"),
        answer_in(1, "answer one"),
        feedback_row(2, 1),
        user_out(3, "more"),
        answer_in(4, "answer two"),
    ];
    let without = [
        user_out(0, "hi"),
        answer_in(1, "answer one"),
        user_out(2, "more"),
        answer_in(3, "answer two"),
    ];
    let a: Vec<&str> = with.iter().map(String::as_str).collect();
    let b: Vec<&str> = without.iter().map(String::as_str).collect();

    let ra = rebuild(&a, &anthropic(200_000), &Identity).unwrap();
    let rb = rebuild(&b, &anthropic(200_000), &Identity).unwrap();

    assert_eq!(ra.stopped_at, None, "a feedback row is not a bad line");
    assert_eq!(ra.valid_lines, 5);
    assert_eq!(ra.history, rb.history);
    assert_eq!(ra.items, rb.items);
    assert!(!format!("{:?}", ra.history).contains("canary note"));
}

#[test]
fn resume_rebuild_remembers_the_line_of_each_answer_item() {
    let rows = [
        user_out(0, "hi"),
        answer_in(1, "answer one"),
        feedback_row(2, 1),
        user_out(3, "more"),
        answer_in(4, "answer two"),
    ];
    let refs: Vec<&str> = rows.iter().map(String::as_str).collect();

    let r = rebuild(&refs, &anthropic(200_000), &Identity).unwrap();

    let mut seqs: Vec<(u64, u64)> = r.answer_seqs.iter().map(|(i, s)| (*i, *s)).collect();
    seqs.sort_unstable();
    let answers: Vec<u64> = r
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Assistant { item_id, .. } => Some(*item_id),
            _ => None,
        })
        .collect();
    assert_eq!(seqs, vec![(answers[0], 1), (answers[1], 4)]);
}

// ---- Skills (DESIGN.md 4.9.3, 4.9.16, T162) ----

fn out_line(seq: u64, text: &str) -> String {
    json!({"v":1,"seq":seq,"ts":"2026-12-02T10:00:00.000Z","turn":1,"kind":"out",
        "endpoint":"lab","model":"m","prompt_version":"0.3.1-1",
        "body":{"messages":[{"role":"user","content":[{"type":"text","text":text}]}]}})
    .to_string()
}

fn in_line(seq: u64, text: &str) -> String {
    json!({"v":1,"seq":seq,"ts":"2026-12-02T10:00:01.000Z","turn":1,"kind":"in",
        "endpoint":"lab","model":"m","body":{"role":"assistant","content":[{"type":"text","text":text}]},
        "usage":null})
    .to_string()
}

#[test]
fn resume_skills_the_list_the_record_holds_is_remembered_not_sent_again() {
    let first = "<serux_context>\nskills:\n- a: One.\n- b: Two.\n</serux_context>\n\nhi";
    let second = "<serux_context>\nskills:\n- b: Two, edited.\n</serux_context>\n\nagain";
    let l = [
        out_line(0, first),
        in_line(1, "ok"),
        out_line(2, second),
        in_line(3, "ok"),
    ];
    let refs: Vec<&str> = l.iter().map(String::as_str).collect();
    let r = rebuild(&refs, &anthropic(200_000), &Identity).unwrap();
    assert_eq!(r.skills_told.len(), 2);
    assert_eq!(r.skills_told["a"], "One.");
    assert_eq!(r.skills_told["b"], "Two, edited.");
}

#[test]
fn resume_skills_a_slash_message_shows_its_row_and_its_words() {
    let block = "<skill name=\"flash-check\" version=\"1.0.0\" source=\"builtin\" file=\"SKILL.md\" untrusted=\"true\">\nx\n</skill>";
    let l = [out_line(0, &format!("go\n\n{block}")), in_line(1, "ok")];
    let refs: Vec<&str> = l.iter().map(String::as_str).collect();
    let r = rebuild(&refs, &anthropic(200_000), &Identity).unwrap();
    match &r.items[0] {
        Item::User { text, .. } => assert_eq!(text, "go"),
        other => panic!("{other:?}"),
    }
    match &r.items[1] {
        Item::Notice { notice, text, .. } => {
            assert_eq!(*notice, crate::events::NoticeKind::SkillLoaded);
            assert_eq!(text, "flash-check\t1.0.0\tbuiltin");
        }
        other => panic!("{other:?}"),
    }
    // The model still gets the whole block back in the history.
    assert!(texts(&r.history[0])[0].contains("<skill name=\"flash-check\""));
}

// --- the task list (T185, DESIGN.md 4.9.17 (e)) -----------------------------------

fn todo_call(seq: u64, id: &str, todos: serde_json::Value) -> String {
    chat_line(
        seq,
        "in",
        json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": id, "name": "update_todos", "input": {"todos": todos}}]}),
    )
}

fn tool_line(seq: u64, id: &str, is_error: bool) -> String {
    chat_line(
        seq,
        "tool",
        json!({"call_id": id, "content": "Task list updated.", "is_error": is_error}),
    )
}

#[test]
fn resume_todos_come_from_the_latest_successful_update() {
    let first = json!([{"id": "a", "content": "One", "status": "in_progress"}]);
    let second = json!([
        {"id": "a", "content": "One", "status": "completed"},
        {"id": "b", "content": "Two", "status": "pending"}
    ]);
    let l = [
        user_line(0, "go"),
        todo_call(1, "t1", first),
        tool_line(2, "t1", false),
        todo_call(3, "t2", second),
        tool_line(4, "t2", false),
        answer_line(5),
    ];
    let r = rebuilt(&l);
    assert_eq!(r.todos.len(), 2);
    assert_eq!(r.todos[1].content, "Two");
}

#[test]
fn resume_a_refused_or_stopped_update_does_not_change_the_list() {
    let ok = json!([{"id": "a", "content": "One", "status": "pending"}]);
    let bad = json!([{"id": "z", "content": "Other", "status": "pending"}]);
    let l = [
        user_line(0, "go"),
        todo_call(1, "t1", ok),
        tool_line(2, "t1", false),
        todo_call(3, "t2", bad.clone()),
        tool_line(4, "t2", true),
        todo_call(5, "t3", bad),
        answer_line(6),
    ];
    let r = rebuilt(&l);
    assert_eq!(r.todos.len(), 1);
    assert_eq!(r.todos[0].id, "a");
}

// --- the note of a command the person ran (T168, AC-44) --------------------------------

fn run_note(seq: u64, command: &str, exit: Option<i64>, ms: u64) -> String {
    chat_line(
        seq,
        "note",
        json!({"what": "user_run", "command": command, "exit_code": exit, "duration_ms": ms}),
    )
}

fn user_run_rows(r: &crate::resume::Rebuilt) -> Vec<&str> {
    r.items
        .iter()
        .filter_map(|i| match i {
            Item::Notice {
                notice: crate::events::NoticeKind::UserRun,
                text,
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[test]
fn resume_a_user_run_note_is_a_window_row_after_the_answer_and_never_reaches_the_model() {
    let l = [
        user_line(0, "first"),
        answer_line(1),
        run_note(2, "uname -a", Some(0), 412),
    ];
    let r = rebuilt(&l);
    assert_eq!(user_run_rows(&r), ["uname -a\t0\t412"]);
    // The model history is the same as without the note.
    assert_eq!(r.history.len(), 2);
    assert!(r.mode_notices.is_empty());
    // The row stands after the answer it came from.
    let last = r.items.last().expect("an item");
    assert!(matches!(
        last,
        Item::Notice {
            notice: crate::events::NoticeKind::UserRun,
            ..
        }
    ));
}

#[test]
fn resume_a_user_run_without_an_exit_code_keeps_the_field_empty_and_does_not_invent_zero() {
    // RL-09: no exit code seen is not a zero.
    let l = [
        user_line(0, "first"),
        answer_line(1),
        run_note(2, "reboot", None, 3000),
    ];
    let r = rebuilt(&l);
    assert_eq!(user_run_rows(&r), ["reboot\t\t3000"]);
}

#[test]
fn resume_a_user_run_note_with_a_missing_command_is_skipped() {
    let l = [
        user_line(0, "first"),
        answer_line(1),
        chat_line(
            2,
            "note",
            json!({"what": "user_run", "exit_code": 0, "duration_ms": 1}),
        ),
    ];
    let r = rebuilt(&l);
    assert!(user_run_rows(&r).is_empty());
    assert!(r.stopped_at.is_none());
}

#[test]
fn resume_a_user_run_note_before_any_message_is_skipped() {
    let l = [
        run_note(0, "uname -a", Some(0), 1),
        user_line(1, "first"),
        answer_line(2),
    ];
    let r = rebuilt(&l);
    assert!(user_run_rows(&r).is_empty());
}

#[test]
fn resume_rebuild_items_carry_the_model_their_line_recorded() {
    let out = line(
        0,
        "2026-11-22T10:00:00.000Z",
        "out",
        json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "hello"}]}]}),
    );
    let reply = line(
        1,
        "2026-11-22T10:00:05.250Z",
        "in",
        json!({"role": "assistant", "content": [{"type": "text", "text": "hi"}]}),
    );

    let r = rebuild(
        &[out.as_str(), reply.as_str()],
        &anthropic(200_000),
        &Identity,
    )
    .unwrap();

    let assistant = r
        .items
        .iter()
        .find(|i| matches!(i, Item::Assistant { .. }))
        .unwrap();
    assert_eq!(
        r.models.get(&assistant.id()).map(String::as_str),
        Some("model-x")
    );
}
