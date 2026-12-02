//! `ask_user` input checks (DESIGN.md 4.9.16, AC-204): a call that is out of
//! range is refused with the name of the field and shows no card.

use serde_json::{json, Value};

use super::{parse_ask_user, QuestionKind, MAX_OPTIONS, MAX_QUESTIONS, OPTION_MAX, QUESTION_MAX};

fn refused(input: Value) -> String {
    parse_ask_user(&input).expect_err("refused").0
}

fn one(question: Value) -> Value {
    json!({ "questions": [question] })
}

#[test]
fn a_single_a_multi_and_a_text_question_are_read_in_order() {
    let call = parse_ask_user(&json!({"questions": [
        {"question": "Which port?", "kind": "single", "options": ["eth0", "eth1"]},
        {"question": "Which symptoms?", "kind": "multi", "options": ["no link", "slow"]},
        {"question": "Anything else?", "kind": "text"},
    ]}))
    .unwrap();

    let kinds: Vec<_> = call.questions.iter().map(|q| q.kind).collect();
    assert_eq!(
        kinds,
        [
            QuestionKind::Single,
            QuestionKind::Multi,
            QuestionKind::Text
        ]
    );
    assert_eq!(call.questions[0].options, ["eth0", "eth1"]);
    assert!(call.questions[2].options.is_empty());
}

#[test]
fn a_text_question_with_an_empty_options_list_is_a_text_question() {
    let call = parse_ask_user(&one(
        json!({"question": "Why?", "kind": "text", "options": []}),
    ))
    .unwrap();
    assert!(call.questions[0].options.is_empty());
}

#[test]
fn the_number_of_questions_is_one_to_the_limit() {
    let q = json!({"question": "Q?", "kind": "text"});
    assert!(refused(json!({"questions": []})).contains("questions"));
    assert!(refused(json!({})).contains("questions"));
    let four = json!({"questions": vec![q.clone(); MAX_QUESTIONS]});
    assert!(parse_ask_user(&four).is_ok());
    let five = json!({"questions": vec![q; MAX_QUESTIONS + 1]});
    assert!(refused(five).contains("questions"));
}

#[test]
fn a_question_is_not_empty_and_not_longer_than_the_limit() {
    let long = "a".repeat(QUESTION_MAX);
    assert!(parse_ask_user(&one(json!({"question": long, "kind": "text"}))).is_ok());
    let too_long = "a".repeat(QUESTION_MAX + 1);
    let why = refused(one(json!({"question": too_long, "kind": "text"})));
    assert!(why.contains("questions[1].question"), "{why}");
    assert!(refused(one(json!({"question": "  ", "kind": "text"}))).contains("question"));
}

#[test]
fn the_kind_must_be_one_of_the_three() {
    let why = refused(one(
        json!({"question": "Q?", "kind": "radio", "options": ["a"]}),
    ));
    assert!(why.contains("questions[1].kind"), "{why}");
    assert!(refused(one(json!({"question": "Q?", "options": ["a"]}))).contains("kind"));
}

#[test]
fn a_single_or_multi_question_needs_one_to_six_options() {
    for kind in ["single", "multi"] {
        let none = refused(one(json!({"question": "Q?", "kind": kind})));
        assert!(none.contains("questions[1].options"), "{none}");
        let empty = refused(one(json!({"question": "Q?", "kind": kind, "options": []})));
        assert!(empty.contains("options"), "{empty}");
        let six: Vec<String> = (0..MAX_OPTIONS).map(|i| format!("o{i}")).collect();
        assert!(parse_ask_user(&one(
            json!({"question": "Q?", "kind": kind, "options": six})
        ))
        .is_ok());
        let seven: Vec<String> = (0..=MAX_OPTIONS).map(|i| format!("o{i}")).collect();
        let why = refused(one(
            json!({"question": "Q?", "kind": kind, "options": seven}),
        ));
        assert!(why.contains("options"), "{why}");
    }
}

#[test]
fn an_option_is_not_empty_not_too_long_and_not_repeated() {
    let long = "x".repeat(OPTION_MAX);
    let ok = json!({"question": "Q?", "kind": "single", "options": [long, "b"]});
    assert!(parse_ask_user(&one(ok)).is_ok());
    let too_long = "x".repeat(OPTION_MAX + 1);
    let bad = json!({"question": "Q?", "kind": "single", "options": [too_long]});
    assert!(refused(one(bad)).contains("options"));
    let blank = json!({"question": "Q?", "kind": "single", "options": ["a", " "]});
    assert!(refused(one(blank)).contains("options"));
    let repeated = json!({"question": "Q?", "kind": "multi", "options": ["a", "b", "a"]});
    assert!(refused(one(repeated)).contains("options"));
    let number = json!({"question": "Q?", "kind": "single", "options": [1]});
    assert!(refused(one(number)).contains("options"));
}

#[test]
fn a_text_question_cannot_carry_options() {
    let why = refused(one(
        json!({"question": "Q?", "kind": "text", "options": ["a"]}),
    ));
    assert!(why.contains("questions[1].options"), "{why}");
}

#[test]
fn a_field_the_schema_does_not_name_is_refused_and_its_value_is_not_echoed() {
    let top = refused(json!({"questions": [], "secret-field": "hunter2"}));
    assert!(!top.contains("hunter2"));
    let inner = refused(one(json!({
        "question": "Q?", "kind": "text", "extra": "hunter2"
    })));
    assert!(
        inner.contains("extra") && !inner.contains("hunter2"),
        "{inner}"
    );
    assert!(refused(json!([1, 2])).contains("JSON"));
}

#[test]
fn html_in_a_question_is_kept_as_it_was_written() {
    let text = "<img src=x onerror=alert(1)> reboot?";
    let call = parse_ask_user(&one(json!({"question": text, "kind": "text"}))).unwrap();
    assert_eq!(call.questions[0].question, text);
}
