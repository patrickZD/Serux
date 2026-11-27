//! `request_user_action` in the tool loop (DESIGN.md 4.9.2, AC-171, T138): the
//! turn waits on a card until the person answers, and a stop cancels it.

use super::*;
use crate::web::ask::UserReply;

const ASK: &str = r#"{"instruction":"Power-cycle the board.","expected_observation":"The boot log starts again."}"#;

/// The user-action question that is waiting, once the window has been told.
fn waiting(e: &Env) -> Option<(String, WebAsk)> {
    let events = e.events.0.lock().unwrap();
    events.iter().rev().find_map(|ev| match &ev.body {
        EventBody::ItemCompleted {
            item:
                Item::ToolCall {
                    call_id,
                    state,
                    ask,
                    ..
                },
        } if *state == ToolState::Asking => Some((call_id.clone(), ask.clone()?)),
        _ => None,
    })
}

fn wait_card(e: &Env) -> (String, WebAsk) {
    assert!(e.until(|| waiting(e).is_some()), "no card was shown");
    waiting(e).unwrap()
}

fn reply(done: bool, text: &str) -> UserReply {
    UserReply {
        done,
        text: text.to_owned(),
    }
}

#[test]
fn user_action_the_card_says_what_to_do_and_what_to_expect_and_the_turn_waits() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.send("it is dead");
    let (call_id, ask) = wait_card(&e);
    assert_eq!(call_id, "a");
    assert_eq!(ask.kind, WebAskKind::UserAction);
    assert_eq!(ask.subject, "Power-cycle the board.");
    assert_eq!(ask.detail.as_deref(), Some("The boot log starts again."));
    // Nothing else goes on while the person has not answered.
    assert_eq!(e.requests().len(), 1);
    assert!(e.rig.runner.requests.lock().unwrap().is_empty());
}

#[test]
fn user_action_a_reply_goes_back_to_the_model_redacted() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.send("it is dead");
    wait_card(&e);
    e.conv
        .answer_user_action("a", reply(true, "LED is on, key sk-secret"))
        .unwrap();
    assert!(e.until_event(completed));

    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("状态：done"), "{}", result.1);
    assert!(result.1.contains("LED is on"));
    assert!(!result.1.contains("sk-secret"), "the reply is redacted");
}

#[test]
fn user_action_declining_is_a_result_not_an_error() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.send("it is dead");
    wait_card(&e);
    e.conv.answer_user_action("a", reply(false, "")).unwrap();
    assert!(e.until_event(completed));
    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2);
    assert!(result.1.contains("状态：declined"), "{}", result.1);
}

#[test]
fn user_action_needs_no_device() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.conv.send("hi".into(), vec![], None, false).unwrap();
    wait_card(&e);
    e.conv.answer_user_action("a", reply(true, "done")).unwrap();
    assert!(e.until_event(completed));
}

#[test]
fn user_action_an_answer_needs_an_open_card_and_only_works_once() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    assert!(e.conv.answer_user_action("a", reply(true, "x")).is_err());
    e.send("go");
    wait_card(&e);
    assert!(e.conv.answer_user_action("zzz", reply(true, "x")).is_err());
    // The web answer does not answer this card, and the reverse.
    assert!(e.conv.answer_web("a", WebAnswer::Allow).is_err());
    e.conv.answer_user_action("a", reply(true, "x")).unwrap();
    assert!(e
        .conv
        .answer_user_action("a", reply(true, "again"))
        .is_err());
}

#[test]
fn user_action_stop_cancels_the_card_and_the_wait() {
    let e = env(vec![
        calls(&[("a", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.send("go");
    wait_card(&e);
    let began = Instant::now();
    e.conv.stop();
    assert!(
        began.elapsed() < Duration::from_millis(200),
        "stop waits for nothing"
    );
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    // The card is closed: it can no longer be answered.
    assert!(e.conv.answer_user_action("a", reply(true, "late")).is_err());
    assert!(
        e.rig.tool_lines().is_empty(),
        "a stopped call is not recorded"
    );
}

#[test]
fn user_action_bad_input_is_refused_without_a_card() {
    let missing = r#"{"instruction":"Do it."}"#;
    let e = env(vec![
        calls(&[("a", "request_user_action", missing)]),
        answer("ok"),
    ]);
    e.send("go");
    assert!(e.until_event(completed));
    assert!(waiting(&e).is_none());
    let result = &last_results(&e.requests()[1])[0];
    assert!(
        result.2 && result.1.contains("expected_observation"),
        "{result:?}"
    );
}
