//! T138, DESIGN.md 4.9.2, 4.6.3, AC-171: the model types keys and waits on a serial
//! console, over the real app pieces (policy, approval, audit, lease, redactor).
//! Only the model, the console and the person are scripted.
//!
//! A child of `ai_exec_e2e`, so it reuses its console, rig and readers.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serux_agent::web::BoxFuture;
use serux_console::ConsoleState;
use serux_llm::Reply;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{action_events, attach, calls, console, tool_results, CONSOLE};
use crate::ai_approve::{Answer, Approvals, Card};

/// A person who answers the cards from a script and counts them.
#[derive(Default)]
struct Person {
    answers: Mutex<VecDeque<Answer>>,
    asked: AtomicUsize,
}

impl Approvals for Person {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let next = self.answers.lock().unwrap().pop_front();
        let nonce = card.nonce;
        Box::pin(async move {
            match next {
                Some(Answer::Approve {
                    acknowledged,
                    edited,
                    ..
                }) => Answer::Approve {
                    nonce,
                    acknowledged,
                    edited,
                    remember: None,
                },
                Some(reject) => reject,
                None => std::future::pending().await,
            }
        })
    }
}

fn person(answers: Vec<Answer>) -> Arc<Person> {
    let p = Arc::new(Person::default());
    p.answers.lock().unwrap().extend(answers);
    p
}

fn yes() -> Answer {
    Answer::Approve {
        nonce: String::new(),
        acknowledged: false,
        edited: None,
        remember: None,
    }
}

fn keys_call(id: &'static str, keys: &[&str]) -> Reply {
    let input = serde_json::json!({
        "connection": CONSOLE,
        "purpose": "leave the pager",
        "keys": keys,
    });
    calls(&[(id, "send_keys", input.to_string())])
}

fn start_with(
    replies: Vec<Reply>,
    person: Arc<Person>,
) -> (Rig, Arc<serux_console::testkit::FakeConsole>) {
    let r = rig_with(replies, person);
    private_endpoint(&r);
    let console = console();
    attach(&r, &console);
    r.bind(CONSOLE);
    (r, console)
}

/// Put the console in a pager and wait until the state machine says so.
fn into_pager(r: &Rig, console: &Arc<serux_console::testkit::FakeConsole>) {
    console.say("line one\r\nline two\r\n(END)");
    let session = r.env.terminals.get(CONSOLE).expect("session");
    let there = r.rt.block_on(async {
        for _ in 0..300 {
            if session.console_state() == ConsoleState::Pager {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    });
    assert!(there, "the console never reached the pager");
}

#[test]
fn console_e2e_q_in_a_pager_is_r0_and_goes_out_without_asking() {
    let p = person(vec![]);
    let (r, console) = start_with(vec![keys_call("k1", &["q"]), answer()], p.clone());
    into_pager(&r, &console);
    let before = console.written().len();

    r.send("leave the pager").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(p.asked.load(Ordering::SeqCst), 0, "R0 needs nobody");
    assert_eq!(&console.written()[before..], b"q");
    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(
        result.1.contains("状态：unknown"),
        "no end signal, no success: {}",
        result.1
    );
    assert!(result.1.contains("R0"));
    assert_eq!(
        action_events(&r),
        [
            "action.proposed",
            "action.decided",
            "action.approved",
            "action.started",
            "action.finished"
        ]
    );
}

#[test]
fn console_e2e_ctrl_c_is_r1_and_waits_for_the_person() {
    let p = person(vec![yes()]);
    let (r, console) = start_with(vec![keys_call("k1", &["ctrl_c"]), answer()], p.clone());
    let before = console.written().len();

    r.send("stop it").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
    assert_eq!(&console.written()[before..], b"\x03");
}

#[test]
fn console_e2e_keys_the_person_refuses_are_not_typed() {
    let p = person(vec![Answer::Reject {
        reason: "not now".into(),
    }]);
    let (r, console) = start_with(vec![keys_call("k1", &["ctrl_c"]), answer()], p);
    let before = console.written().len();

    r.send("stop it").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(
        console.written().len(),
        before,
        "nothing reached the device"
    );
    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：rejected_by_user"),
        "{result:?}"
    );
    assert!(result.1.contains("not now"));
    let events = action_events(&r);
    assert_eq!(events.last().map(String::as_str), Some("action.rejected"));
    assert!(!events.iter().any(|e| e == "action.started"));
}

#[test]
fn console_e2e_a_login_prompt_takes_no_keys_and_nobody_is_asked() {
    let p = person(vec![]);
    let (r, console) = start_with(vec![keys_call("k1", &["enter"]), answer()], p.clone());
    console.say("\r\nthor login: ");
    let session = r.env.terminals.get(CONSOLE).expect("session");
    assert!(r.rt.block_on(async {
        for _ in 0..300 {
            if session.console_state() == ConsoleState::LoginPrompt {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    }));
    let before = console.written().len();

    r.send("press enter").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(p.asked.load(Ordering::SeqCst), 0);
    assert_eq!(console.written().len(), before);
    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：console_state"),
        "{result:?}"
    );
    assert!(result.1.contains("login_prompt"));
}

#[test]
fn console_e2e_text_that_is_a_forbidden_command_is_never_typed() {
    let p = person(vec![]);
    let input = serde_json::json!({
        "connection": CONSOLE,
        "purpose": "type it",
        "text": "rm -rf /",
    });
    let reply = calls(&[("k1", "send_keys", input.to_string())]);
    let (r, console) = start_with(vec![reply, answer()], p.clone());
    let before = console.written().len();

    r.send("type it").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(p.asked.load(Ordering::SeqCst), 0);
    assert_eq!(console.written().len(), before);
    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：forbidden"),
        "{result:?}"
    );
}

#[test]
fn console_e2e_wait_for_sees_text_the_console_prints_and_sends_nothing() {
    let p = person(vec![]);
    let input = serde_json::json!({
        "connection": CONSOLE,
        "pattern": "login:",
        "timeout_s": 5,
    });
    let reply = calls(&[("w1", "wait_for", input.to_string())]);
    let (r, console) = start_with(vec![reply, answer()], p.clone());
    let before = console.written().len();
    let speaker = console.clone();
    r.rt.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        speaker.say("\r\nthor login: ");
    });

    r.send("wait for the prompt").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(
        console.written().len(),
        before,
        "a wait sends nothing (RL-01)"
    );
    assert_eq!(p.asked.load(Ordering::SeqCst), 0);
    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("匹配：是"), "{}", result.1);
    assert!(
        result.1.contains("<device_output"),
        "the output is untrusted data"
    );
    assert!(action_events(&r).is_empty(), "a read is not an action");
}

#[test]
fn console_e2e_wait_for_that_times_out_says_so() {
    let p = person(vec![]);
    let input = serde_json::json!({
        "connection": CONSOLE,
        "pattern": "never-printed",
        "timeout_s": 1,
    });
    let reply = calls(&[("w1", "wait_for", input.to_string())]);
    let (r, _console) = start_with(vec![reply, answer()], p);

    r.send("wait").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(!result.2);
    assert!(
        result.1.contains("匹配：否") && result.1.contains("timed_out"),
        "{}",
        result.1
    );
}

#[test]
fn console_e2e_a_pattern_that_is_not_a_regex_is_the_models_to_fix() {
    let p = person(vec![]);
    let input = serde_json::json!({"connection": CONSOLE, "pattern": "(unclosed"});
    let reply = calls(&[("w1", "wait_for", input.to_string())]);
    let (r, _console) = start_with(vec![reply, answer()], p);

    r.send("wait").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：bad_pattern"),
        "{result:?}"
    );
}

// Maintainer 2026-11-30, a real board over serial: the shell sat idle at its prompt
// and printed nothing, so the state stayed `unknown`. The refusal now says what to
// do; an approved Enter brings the prompt and `run_command` is accepted.
#[test]
fn console_e2e_a_silent_console_is_woken_with_enter_and_then_runs_commands() {
    let p = person(vec![yes(), yes()]);
    let replies = vec![
        super::run_call("r1", "uname -a", None),
        keys_call("k1", &["enter"]),
        super::run_call("r2", "uname -a", None),
        answer(),
    ];
    let r = rig_with(replies, p);
    private_endpoint(&r);
    let console = console();
    let link: Arc<dyn serux_transport::ByteLink> = console.clone();
    let session = super::attach_link(&r, CONSOLE, link);
    assert_eq!(session.console_state(), ConsoleState::Unknown);
    r.bind(CONSOLE);

    r.send("what is this board").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let refused = &tool_results(&r, 1)[0];
    assert!(
        refused.2 && refused.1.starts_with("错误：console_state"),
        "{refused:?}"
    );
    assert!(refused.1.contains("send_keys") && refused.1.contains("enter"));
    let woke = &tool_results(&r, 2)[0];
    assert!(!woke.2, "{woke:?}");
    assert_eq!(session.console_state(), ConsoleState::ShellIdle);
    let ran = &tool_results(&r, 3)[0];
    assert!(!ran.2 && ran.1.contains("Linux thor"), "{ran:?}");
}
