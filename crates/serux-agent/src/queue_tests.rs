//! T184, DESIGN.md 4.9.17 (d), AC-222: a message typed while a turn runs waits in
//! a queue in memory. It goes to the model at the next tool-result boundary, or
//! as the first message of the next turn when the turn ends without a tool call.
//! Stop empties the queue and hands the text back.

use super::*;
use crate::conversation::OpError;

const READ_CALL: &str = r#"{"connection":"ssh:lab","view":"lines"}"#;

fn queue_of(e: &Env) -> Vec<(u64, String)> {
    e.conv
        .queued()
        .into_iter()
        .map(|q| (q.id, q.text))
        .collect()
}

fn enqueue(e: &Env, text: &str) -> u64 {
    e.conv
        .enqueue(text.into(), vec![], Some("thor-a".into()), false, vec![])
        .unwrap()
}

fn user_texts(req: &serux_llm::TurnRequest) -> Vec<String> {
    req.history
        .iter()
        .filter(|m| m.role == serux_llm::Role::User)
        .flat_map(|m| m.blocks.iter())
        .filter_map(|b| match b {
            ContentBlock::Text(t) => Some(t.as_str().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn queue_a_message_typed_while_the_model_streams_is_held_and_listed() {
    let e = env(vec![Reply::Hang(vec![])]);
    e.send("first");
    assert!(e.until(|| e.requests().len() == 1));
    let id = enqueue(&e, "second");
    assert_eq!(queue_of(&e), vec![(id, "second".to_owned())]);
    assert!(
        e.events.0.lock().unwrap().iter().any(
            |ev| matches!(&ev.body, EventBody::QueueChanged { queued, .. } if queued.len() == 1)
        ),
        "the window is told"
    );
    assert_eq!(e.requests().len(), 1, "nothing was sent to the model yet");
}

#[test]
fn queue_an_idle_conversation_does_not_queue() {
    let e = env(vec![answer("one")]);
    let err = e
        .conv
        .enqueue("x".into(), vec![], Some("thor-a".into()), false, vec![])
        .expect_err("idle");
    assert_eq!(err, OpError::NotRunning);
    assert!(queue_of(&e).is_empty());
}

#[test]
fn queue_a_message_is_delivered_at_the_next_tool_result_boundary() {
    let e = env(vec![
        calls(&[("a", "read_terminal", READ_CALL)]),
        answer("done"),
    ]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.send("first");
    // Typed while the first model request is still being prepared or streamed.
    assert!(e.until(|| e.conv.snapshot().phase != Phase::Idle));
    enqueue(&e, "also check the clock");
    assert!(e.until_event(completed));

    let reqs = e.requests();
    assert_eq!(reqs.len(), 2, "no extra request");
    assert!(!user_texts(&reqs[0])
        .iter()
        .any(|t| t.contains("also check")));
    let second = user_texts(&reqs[1]);
    assert!(
        second.iter().any(|t| t.contains("also check the clock")),
        "{second:?}"
    );
    assert!(queue_of(&e).is_empty());
    let items = e.conv.snapshot().items;
    let users: Vec<_> = items
        .iter()
        .filter_map(|i| match i {
            Item::User { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(users, ["first", "also check the clock"], "shown in order");
}

#[test]
fn queue_what_is_left_when_the_turn_ends_without_a_tool_call_starts_the_next_turn() {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first");
    assert!(e.until(|| e.conv.snapshot().phase != Phase::Idle));
    enqueue(&e, "second");
    assert!(e.until(|| e.requests().len() == 2));
    assert!(e.until(|| e.conv.snapshot().phase == Phase::Idle && queue_of(&e).is_empty()));
    let second = user_texts(&e.requests()[1]);
    assert!(second.iter().any(|t| t == "second"), "{second:?}");
}

#[test]
fn queue_a_retracted_message_is_never_sent() {
    let e = env(vec![Reply::Hang(vec![])]);
    e.send("first");
    assert!(e.until(|| e.conv.snapshot().phase != Phase::Idle));
    let keep = enqueue(&e, "keep");
    let drop = enqueue(&e, "drop me");
    e.conv.unqueue(drop).unwrap();
    assert_eq!(queue_of(&e), vec![(keep, "keep".to_owned())]);
    assert_eq!(e.conv.unqueue(drop), Err(OpError::NoSuchQueued));
}

#[test]
fn queue_stop_empties_it_and_hands_the_text_back_in_the_event() {
    let e = env(vec![Reply::Hang(vec![])]);
    e.send("first");
    assert!(e.until(|| e.requests().len() == 1));
    enqueue(&e, "one");
    enqueue(&e, "two");
    e.conv.stop();
    assert!(queue_of(&e).is_empty());
    let handed_back: Vec<String> = e
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|ev| match &ev.body {
            EventBody::QueueChanged { returned, .. } => Some(returned.clone()),
            _ => None,
        })
        .flatten()
        .map(|q| q.text)
        .collect();
    assert_eq!(handed_back, ["one", "two"], "no typed word is lost");
    assert_eq!(e.requests().len(), 1, "nothing was sent for them");
}

#[test]
fn queue_a_failed_turn_hands_the_text_back_too() {
    let e = env(vec![Reply::StartError(serux_llm::LlmError::Network)]);
    e.send("first");
    assert!(e.until(|| e.conv.snapshot().phase != Phase::Idle));
    // May already have failed; either way the text must not be lost.
    let queued = e
        .conv
        .enqueue("later".into(), vec![], Some("thor-a".into()), false, vec![]);
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    if queued.is_ok() {
        assert!(queue_of(&e).is_empty());
        assert!(e.events.0.lock().unwrap().iter().any(|ev| matches!(
            &ev.body,
            EventBody::QueueChanged { returned, .. } if returned.iter().any(|q| q.text == "later")
        )));
    }
}

#[test]
fn queue_a_large_message_still_needs_the_confirmation() {
    let e = env(vec![Reply::Hang(vec![])]);
    e.send("first");
    assert!(e.until(|| e.conv.snapshot().phase != Phase::Idle));
    let big = "x".repeat(crate::conversation::LARGE_SEND_BYTES + 1);
    let err = e
        .conv
        .enqueue(big.clone(), vec![], Some("thor-a".into()), false, vec![])
        .expect_err("too large");
    assert_eq!(err, OpError::TooLarge);
    assert!(e
        .conv
        .enqueue(big, vec![], Some("thor-a".into()), true, vec![])
        .is_ok());
}
