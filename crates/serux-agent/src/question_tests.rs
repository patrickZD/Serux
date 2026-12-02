//! What a question card's answer means and what the model is told (DESIGN.md
//! 4.9.16, AC-204, AC-206): the fixed sentences, the answer lines, and which
//! answers a card can give at all.

use super::*;
use crate::tools::{Question, QuestionKind};

fn question(kind: QuestionKind, options: &[&str]) -> Question {
    Question {
        question: "Q?".to_owned(),
        kind,
        options: options.iter().map(|o| (*o).to_owned()).collect(),
    }
}

/// One of each kind.
fn three() -> Vec<Question> {
    vec![
        question(QuestionKind::Single, &["eth0", "eth1"]),
        question(QuestionKind::Multi, &["no link", "slow", "flaps"]),
        question(QuestionKind::Text, &[]),
    ]
}

fn picked(choices: &[usize]) -> Answer {
    Answer {
        choices: choices.to_vec(),
        text: String::new(),
    }
}

fn typed(text: &str) -> Answer {
    Answer {
        choices: Vec::new(),
        text: text.to_owned(),
    }
}

fn submit(answers: Vec<Answer>) -> QuestionReply {
    QuestionReply::Submit { answers }
}

#[test]
fn an_answer_has_a_status_line_a_fixed_sentence_and_one_line_per_question() {
    let reply = submit(vec![
        picked(&[1]),
        picked(&[0, 2]),
        typed("after the upgrade"),
    ]);

    let settled = settle(&three(), &reply).unwrap();

    assert_eq!(settled.state, QuestionState::Answered);
    assert_eq!(settled.answered, 3);
    assert_eq!(
        settled.text,
        "状态：answered\n用户已回答。\n第 1 题：eth1\n第 2 题：no link；flaps\n第 3 题：after the upgrade"
    );
}

#[test]
fn a_question_left_empty_reads_not_answered_and_is_not_counted() {
    let reply = submit(vec![picked(&[]), picked(&[1]), typed("   ")]);

    let settled = settle(&three(), &reply).unwrap();

    assert_eq!(settled.answered, 1);
    assert!(settled.text.contains("第 1 题：未回答"), "{}", settled.text);
    assert!(settled.text.contains("第 2 题：slow"));
    assert!(settled.text.contains("第 3 题：未回答"));
}

#[test]
fn a_submit_with_nothing_filled_in_is_still_an_answer_with_zero_answered() {
    let reply = submit(vec![picked(&[]), picked(&[]), typed("")]);

    let settled = settle(&three(), &reply).unwrap();

    assert_eq!(settled.state, QuestionState::Answered);
    assert_eq!(settled.answered, 0);
}

#[test]
fn several_picks_are_joined_in_the_order_of_the_options_whatever_the_click_order() {
    let reply = submit(vec![picked(&[0]), picked(&[2, 0, 1]), typed("x")]);

    let settled = settle(&three(), &reply).unwrap();

    assert!(
        settled.text.contains("第 2 题：no link；slow；flaps"),
        "{}",
        settled.text
    );
}

#[test]
fn skipping_has_its_own_fixed_text_and_counts_nothing() {
    let settled = settle(&three(), &QuestionReply::Skip).unwrap();

    assert_eq!(settled.state, QuestionState::Skipped);
    assert_eq!(settled.answered, 0);
    assert_eq!(
        settled.text,
        "状态：skipped\n用户跳过了这些问题，没有回答。请按现有信息继续，或说明还缺什么。"
    );
}

#[test]
fn a_model_switch_has_its_own_fixed_text() {
    let settled = settle(&three(), &QuestionReply::Supersede).unwrap();

    assert_eq!(settled.state, QuestionState::Superseded);
    assert_eq!(
        settled.text,
        "状态：superseded\n用户换了模型，请重新提出问题。"
    );
}

#[test]
fn the_text_of_a_stopped_card_is_fixed_too() {
    assert_eq!(
        STOPPED_QUESTION_TEXT,
        "状态：stopped\n用户停止了本轮，问题没有回答。"
    );
}

#[test]
fn the_four_states_have_the_names_the_audit_event_uses() {
    let names: Vec<_> = [
        QuestionState::Answered,
        QuestionState::Skipped,
        QuestionState::Stopped,
        QuestionState::Superseded,
    ]
    .iter()
    .map(|s| s.as_str())
    .collect();
    assert_eq!(names, ["answered", "skipped", "stopped", "superseded"]);
}

#[test]
fn a_reply_that_does_not_fit_the_card_is_refused() {
    let q = three();
    let one_short = submit(vec![picked(&[0]), picked(&[0])]);
    let too_many = submit(vec![picked(&[0]), picked(&[0]), typed("x"), typed("y")]);
    // An option the card does not have.
    let out_of_range = submit(vec![picked(&[2]), picked(&[]), typed("")]);
    // Two picks for a single question, and the same pick twice.
    let two_for_single = submit(vec![picked(&[0, 1]), picked(&[]), typed("")]);
    let repeated = submit(vec![picked(&[]), picked(&[1, 1]), typed("")]);
    // A pick for a text question, and typed text for a choice.
    let pick_for_text = submit(vec![picked(&[]), picked(&[]), picked(&[0])]);
    let text_for_single = submit(vec![typed("eth0"), picked(&[]), typed("")]);

    for bad in [
        one_short,
        too_many,
        out_of_range,
        two_for_single,
        repeated,
        pick_for_text,
        text_for_single,
    ] {
        assert_eq!(settle(&q, &bad), None, "{bad:?}");
    }
}

#[test]
fn a_typed_answer_is_at_most_the_limit_counted_in_characters() {
    let q = vec![question(QuestionKind::Text, &[])];
    let at_limit = "字".repeat(ANSWER_TEXT_MAX);
    let over = "字".repeat(ANSWER_TEXT_MAX + 1);

    assert!(settle(&q, &submit(vec![typed(&at_limit)])).is_some());
    assert_eq!(settle(&q, &submit(vec![typed(&over)])), None);
}

#[test]
fn a_line_break_in_a_typed_answer_cannot_start_another_answer_line() {
    let q = vec![question(QuestionKind::Text, &[])];

    let settled = settle(&q, &submit(vec![typed("a\n第 2 题：b\r\nc")])).unwrap();

    assert_eq!(settled.text.lines().count(), 3, "{}", settled.text);
    assert!(settled.text.ends_with("第 1 题：a 第 2 题：b  c"));
}

#[test]
fn a_reply_reads_from_the_json_the_window_sends() {
    let submit: QuestionReply =
        serde_json::from_str(r#"{"action":"submit","answers":[{"choices":[1]},{"text":"hi"},{}]}"#)
            .unwrap();
    let skip: QuestionReply = serde_json::from_str(r#"{"action":"skip"}"#).unwrap();
    let supersede: QuestionReply = serde_json::from_str(r#"{"action":"supersede"}"#).unwrap();

    assert_eq!(
        submit,
        QuestionReply::Submit {
            answers: vec![picked(&[1]), typed("hi"), Answer::default()]
        }
    );
    assert_eq!(skip, QuestionReply::Skip);
    assert_eq!(supersede, QuestionReply::Supersede);
    assert!(serde_json::from_str::<QuestionReply>(r#"{"action":"approve"}"#).is_err());
}
