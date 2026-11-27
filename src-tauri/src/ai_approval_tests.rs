//! The desk between the approval and the window (T139, AC-167).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serux_policy::AiAction;
use serux_types::risk::Risk;

use super::{AnswerError, AnswerIn, ApprovalDesk, ApprovalEvent, Emit};
use crate::ai_approve::{Answer, Approvals, Card};

fn card(id: &str) -> Card {
    Card {
        action: AiAction {
            id: id.to_owned(),
            connection: "c1".to_owned(),
            command: "systemctl restart x".to_owned(),
        },
        risk: Risk::R1,
        strong: false,
        nonce: "n-1".to_owned(),
        call_id: "call-1".to_owned(),
        channel: "exec".to_owned(),
        dirty: false,
        can_remember: true,
        purpose: "p".to_owned(),
        expected_effect: "e".to_owned(),
        rollback: None,
    }
}

fn desk() -> (Arc<ApprovalDesk>, Arc<Mutex<Vec<ApprovalEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let emit: Emit = Arc::new(move |e| sink.lock().unwrap().push(e));
    (Arc::new(ApprovalDesk::new(emit)), seen)
}

fn never() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

#[tokio::test]
async fn card_is_opened_then_answer_resolves_the_wait() {
    let (desk, seen) = desk();
    let waiter = {
        let desk = Arc::clone(&desk);
        tokio::spawn(async move { desk.ask(card("a1"), never()).await })
    };
    tokio::task::yield_now().await;
    assert!(matches!(
        seen.lock().unwrap().first(),
        Some(ApprovalEvent::Open(c)) if c.action_id == "a1" && c.nonce == "n-1"
    ));
    desk.answer(
        "a1",
        AnswerIn::Approve {
            nonce: "n-1".to_owned(),
            acknowledged: false,
            edited: None,
            remember: None,
        },
    )
    .unwrap();
    let got = waiter.await.unwrap();
    assert!(matches!(got, Answer::Approve { ref nonce, .. } if nonce == "n-1"));
    // An answered card is not reported closed: the window already removed it.
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn reject_reason_comes_back() {
    let (desk, _seen) = desk();
    let waiter = {
        let desk = Arc::clone(&desk);
        tokio::spawn(async move { desk.ask(card("a2"), never()).await })
    };
    tokio::task::yield_now().await;
    desk.answer(
        "a2",
        AnswerIn::Reject {
            reason: "not now".to_owned(),
        },
    )
    .unwrap();
    assert_eq!(
        waiter.await.unwrap(),
        Answer::Reject {
            reason: "not now".to_owned()
        }
    );
}

#[tokio::test]
async fn a_dropped_wait_closes_the_card_and_forgets_it() {
    let (desk, seen) = desk();
    let waiter = {
        let desk = Arc::clone(&desk);
        tokio::spawn(async move { desk.ask(card("a3"), never()).await })
    };
    tokio::task::yield_now().await;
    waiter.abort();
    let _ = waiter.await;
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .any(|e| matches!(e, ApprovalEvent::Closed { action_id } if action_id == "a3")));
    let late = desk.answer(
        "a3",
        AnswerIn::Reject {
            reason: String::new(),
        },
    );
    assert_eq!(late, Err(AnswerError::Unknown));
}

#[tokio::test]
async fn unknown_and_second_answers_are_refused() {
    let (desk, _seen) = desk();
    let reject = || AnswerIn::Reject {
        reason: String::new(),
    };
    assert_eq!(desk.answer("nope", reject()), Err(AnswerError::Unknown));
    let waiter = {
        let desk = Arc::clone(&desk);
        tokio::spawn(async move { desk.ask(card("a4"), never()).await })
    };
    tokio::task::yield_now().await;
    assert_eq!(desk.answer("a4", reject()), Ok(()));
    assert_eq!(desk.answer("a4", reject()), Err(AnswerError::Unknown));
    let _ = waiter.await;
}

#[test]
fn the_event_has_the_names_the_window_reads() {
    let (desk, seen) = desk();
    drop(desk.ask(card("a9"), never()));
    let open = seen.lock().unwrap()[0].clone();
    let json = serde_json::to_value(&open).unwrap();
    let mut keys: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "actionId",
            "callId",
            "canRemember",
            "channel",
            "command",
            "connection",
            "dirty",
            "expectedEffect",
            "kind",
            "nonce",
            "purpose",
            "risk",
            "rollback",
            "strong"
        ]
    );
    assert_eq!(json["kind"], "open");
}
