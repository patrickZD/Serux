//! T139, DESIGN.md 3.2, 4.8.3, AC-167: after "don't ask again" the same kind of
//! command runs without a card, on this device only, and the change is audited.
//!
//! A child of `ai_exec_e2e`, so it reuses its console, rig and readers.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serux_agent::web::BoxFuture;
use serux_console::testkit::FakeConsole;
use serux_llm::Reply;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{attach, calls, tool_results, CONSOLE};
use crate::ai_approve::{Answer, Approvals, Card, Remember};

/// A person who approves the first card and asks to remember it.
struct Person {
    remember: Remember,
    asked: AtomicUsize,
    answers: Mutex<VecDeque<bool>>,
}

impl Person {
    fn new(remember: Remember) -> Arc<Self> {
        Arc::new(Self {
            remember,
            asked: AtomicUsize::new(0),
            answers: Mutex::new(VecDeque::from([true])),
        })
    }
}

impl Approvals for Person {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let remember = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(false)
            .then_some(self.remember);
        let nonce = card.nonce;
        Box::pin(async move {
            match remember {
                Some(scope) => Answer::Approve {
                    nonce,
                    acknowledged: false,
                    edited: None,
                    remember: Some(scope),
                },
                None => std::future::pending().await,
            }
        })
    }
}

fn mkdir_calls() -> Reply {
    let one = |dir: &str| {
        serde_json::json!({
            "connection": CONSOLE,
            "command": format!("mkdir /tmp/{dir}"),
            "purpose": "make a folder",
            "expected_effect": "a folder appears",
        })
        .to_string()
    };
    calls(&[
        ("c1", "run_command", one("a")),
        ("c2", "run_command", one("b")),
    ])
}

fn start(person: Arc<Person>) -> (Rig, Arc<FakeConsole>) {
    let r = rig_with(vec![mkdir_calls(), answer()], person);
    private_endpoint(&r);
    let console = FakeConsole::new()
        .with_command("mkdir /tmp/a", "")
        .with_command("mkdir /tmp/b", "");
    attach(&r, &console);
    (r, console)
}

fn session_events(r: &Rig) -> String {
    r.env
        .sessions
        .flush("thor-a", time::OffsetDateTime::now_utc())
        .expect("flush");
    std::fs::read_to_string(r.session.join("events.jsonl")).expect("events")
}

#[test]
fn ai_remember_e2e_session_choice_skips_the_second_card_and_is_audited() {
    let person = Person::new(Remember::Session);
    let (r, console) = start(person.clone());
    r.send("make two folders").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(person.asked.load(Ordering::SeqCst), 1);
    let results = tool_results(&r, 1);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|x| !x.2), "{results:?}");
    let sent = String::from_utf8_lossy(&console.written()).into_owned();
    assert!(sent.contains("mkdir /tmp/a") && sent.contains("mkdir /tmp/b"));
    let events = session_events(&r);
    assert_eq!(events.matches("rule.changed").count(), 1, "{events}");
}

#[test]
fn ai_remember_e2e_device_choice_is_kept_on_the_device() {
    let person = Person::new(Remember::Device);
    let (r, _console) = start(person.clone());
    r.send("make two folders").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(person.asked.load(Ordering::SeqCst), 1);
    let rules = r.env.catalog.device("thor-a").expect("device").rules;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].pattern, "mkdir *");
}
