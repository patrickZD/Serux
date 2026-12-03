//! T184, DESIGN.md 4.9.17 (d), AC-222: a message typed while a turn runs waits in
//! memory. Nothing of it reaches the model, the audit or `chat.jsonl` until it is
//! delivered; then it goes the way of any message, redacted. A stop hands the text
//! back and leaves no trace of it on disk. Only the model is scripted.
//!
//! A child of `ai_commands::tests`, so it reuses the rig.

use serux_agent::EventBody;
use serux_llm::Reply;

use super::{answer, has, private_endpoint, rig, Rig};

const SECRET: &str = "sk-live-123456";

fn typed_while_running(r: &Rig, text: &str) -> u64 {
    assert!(
        r.until(|_| !r.adapter.requests().is_empty()),
        "first request"
    );
    r.ai.enqueue_tab(&r.key(), text.into(), vec![], false, vec![])
        .expect("queued")
}

fn on_disk(r: &Rig) -> String {
    let mut all = String::new();
    for file in ["chat.jsonl", "events.jsonl"] {
        for line in r.lines(file) {
            all.push_str(&line.to_string());
        }
    }
    all
}

#[test]
fn queue_a_waiting_message_is_not_on_disk_nor_sent_and_a_stop_hands_it_back() {
    let r = rig(vec![Reply::Hang(vec![])]);
    private_endpoint(&r);
    r.send("first").unwrap();
    typed_while_running(&r, &format!("also this {SECRET}"));

    assert!(!on_disk(&r).contains("also this"), "not written yet");
    assert!(
        !format!("{:?}", r.adapter.requests()).contains("also this"),
        "not sent yet"
    );

    r.ai.stop(false);
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnStopped { .. }))));
    let handed_back = r.events.0.lock().unwrap().iter().any(|e| {
        matches!(&e.body, EventBody::QueueChanged { returned, .. }
            if returned.iter().any(|q| q.text.contains("also this")))
    });
    assert!(handed_back, "the text goes back to the input box");
    assert!(
        !on_disk(&r).contains("also this"),
        "a stop leaves no trace on disk"
    );
    assert_eq!(r.adapter.requests().len(), 1, "no request was made for it");
}

/// Delivery over the real app pieces. The message is queued right after the send, while the
/// turn is still active, so the order is fixed: the first turn ends without a tool call and
/// the queued message starts the next one.
#[test]
fn queue_a_delivered_message_is_redacted_and_recorded_like_any_message() {
    let r = rig(vec![answer(), answer()]);
    private_endpoint(&r);
    r.send("first").unwrap();
    r.ai.enqueue_tab(
        &r.key(),
        format!("my key is {SECRET}"),
        vec![],
        false,
        vec![],
    )
    .expect("queued while the turn is active");
    assert!(r.until(|e| super::completed_turns(e) == 2));

    let second = format!("{:?}", r.adapter.requests()[1].history);
    assert!(second.contains("my key is"), "delivered");
    assert!(!second.contains(SECRET), "redacted before it left");
    assert!(!on_disk(&r).contains(SECRET), "not on disk in the clear");
    let chat = r.lines("chat.jsonl");
    assert_eq!(
        chat.iter().filter(|l| l["kind"] == "out").count(),
        2,
        "one out line per request"
    );
    assert!(
        r.audit_types()
            .iter()
            .filter(|t| *t == "llm.request")
            .count()
            == 2,
        "each request is audited before it goes"
    );
    assert!(r.ai.queued_len(&r.key()) == 0, "the queue is empty");
}
