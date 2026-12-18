//! The desk between the approval and the window (T139, AC-167).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serux_policy::AiAction;
use serux_types::permission::Mode;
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
        linked_device: None,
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
        .any(|e| matches!(e, ApprovalEvent::Closed { action_id, .. } if action_id == "a3")));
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
            "chat",
            "command",
            "connection",
            "dirty",
            "expectedEffect",
            "key",
            "kind",
            "linkedDevice",
            "nonce",
            "purpose",
            "risk",
            "rollback",
            "strong"
        ]
    );
    assert_eq!(json["kind"], "open");
}

#[test]
fn approval_event_carries_the_key() {
    let (desk, seen) = desk();
    drop(desk.ask_for(Some("tab-1".to_owned()), card("k1"), never()));
    drop(desk.ask(card("k2"), never()));
    let events = seen.lock().unwrap().clone();
    let json = serde_json::to_value(&events[0]).unwrap();
    assert_eq!(json["key"], "tab-1");
    let general = serde_json::to_value(&events[2]).unwrap();
    assert!(general["key"].is_null());
    // The close of a dropped card names the same tab.
    let closed = serde_json::to_value(&events[1]).unwrap();
    assert_eq!(closed["kind"], "closed");
    assert_eq!(closed["key"], "tab-1");
}

#[tokio::test]
async fn an_answer_with_the_wrong_key_is_refused() {
    let (desk, _seen) = desk();
    let waiter = {
        let desk = Arc::clone(&desk);
        tokio::spawn(async move {
            desk.ask_for(Some("tab-1".to_owned()), card("w1"), never())
                .await
        })
    };
    tokio::task::yield_now().await;
    let reject = || AnswerIn::Reject {
        reason: String::new(),
    };
    let other = Some("tab-2".to_owned());
    assert_eq!(
        desk.answer_for("w1", &other, reject()),
        Err(AnswerError::Unknown)
    );
    assert_eq!(desk.answer("w1", reject()), Err(AnswerError::Unknown));
    // The refusal left the card waiting for its own tab.
    let own = Some("tab-1".to_owned());
    assert_eq!(desk.answer_for("w1", &own, reject()), Ok(()));
    let _ = waiter.await;
}

#[tokio::test]
async fn open_cards_lists_only_the_cards_of_that_key() {
    let (desk, _seen) = desk();
    let mut waiters = Vec::new();
    for (key, id) in [(Some("tab-1"), "o1"), (Some("tab-2"), "o2"), (None, "o3")] {
        let desk = Arc::clone(&desk);
        let key = key.map(str::to_owned);
        waiters.push(tokio::spawn(async move {
            desk.ask_for(key, card(id), never()).await
        }));
    }
    tokio::task::yield_now().await;
    let ids = |key: Option<&str>| -> Vec<String> {
        let key = key.map(str::to_owned);
        desk.open_cards(&key)
            .into_iter()
            .map(|c| c.action_id)
            .collect()
    };
    assert_eq!(ids(Some("tab-1")), vec!["o1"]);
    assert_eq!(ids(None), vec!["o3"]);
    assert!(ids(Some("tab-3")).is_empty());
    for w in waiters {
        w.abort();
    }
}

fn strong_card(id: &str, nonce: &str) -> Card {
    Card {
        risk: Risk::R2,
        strong: true,
        nonce: nonce.to_owned(),
        ..card(id)
    }
}

async fn open_two(
    desk: &Arc<ApprovalDesk>,
) -> (
    tokio::task::JoinHandle<Answer>,
    tokio::task::JoinHandle<Answer>,
) {
    let a = {
        let desk = Arc::clone(desk);
        tokio::spawn(async move { desk.ask(card("r1"), never()).await })
    };
    let b = {
        let desk = Arc::clone(desk);
        tokio::spawn(async move { desk.ask(strong_card("r2", "n-2"), never()).await })
    };
    tokio::task::yield_now().await;
    (a, b)
}

// T180, AC-218: a card opened under `ask` is let go when the person switches to `auto`.
#[tokio::test]
async fn switching_to_auto_releases_r1_cards_and_leaves_r2() {
    let (desk, _seen) = desk();
    let (r1, r2) = open_two(&desk).await;
    let n = desk.settle_for_mode(Mode::Auto, |c| c.connection == "c1");
    assert_eq!(n, 1);
    let got = r1.await.unwrap();
    assert!(matches!(got, Answer::Released { ref nonce, mode: Mode::Auto } if nonce == "n-1"));
    assert_eq!(desk.open_cards(&None).len(), 1);
    assert_eq!(desk.open_cards(&None)[0].action_id, "r2");
    r2.abort();
}

#[tokio::test]
async fn switching_to_observe_rejects_every_waiting_card() {
    let (desk, _seen) = desk();
    let (r1, r2) = open_two(&desk).await;
    assert_eq!(desk.settle_for_mode(Mode::Observe, |_| true), 2);
    assert!(matches!(r1.await.unwrap(), Answer::Reject { .. }));
    assert!(matches!(r2.await.unwrap(), Answer::Reject { .. }));
    assert!(desk.open_cards(&None).is_empty());
}

#[tokio::test]
async fn switching_to_ask_and_other_devices_touch_nothing() {
    let (desk, _seen) = desk();
    let (r1, r2) = open_two(&desk).await;
    assert_eq!(desk.settle_for_mode(Mode::Ask, |_| true), 0);
    assert_eq!(
        desk.settle_for_mode(Mode::Auto, |c| c.connection == "other"),
        0
    );
    assert_eq!(desk.open_cards(&None).len(), 2);
    r1.abort();
    r2.abort();
}
