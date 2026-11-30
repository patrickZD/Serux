//! T138, DESIGN.md 4.9.2, ADR-0051, RL-03, AC-171: the model logs in on a serial
//! console. The user and the password never reach the model, the audit or any
//! file; only the shell prompt does. A canary password goes through the whole run
//! and is looked for everywhere afterwards.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig and readers.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_agent::web::BoxFuture;
use serux_console::testkit::FakeConsole;
use serux_console::{ConsoleState, LoginAnswer};
use serux_llm::Reply;
use serux_transport::ByteLink;
use serux_types::secret::WriteBytes;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{action_events, calls, tool_results, CONSOLE};
use crate::ai_approve::{Answer, Approvals, Card};
use crate::serial_login::LoginSource;
use crate::term_model::{run, TermModel};

const CANARY: &str = "CANARY-login-e2e-pw-71c2";

/// Answers the card "yes" or "no".
struct Person(Mutex<VecDeque<bool>>);

impl Approvals for Person {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        let yes = self.0.lock().unwrap().pop_front().unwrap_or(false);
        let nonce = card.nonce;
        Box::pin(async move {
            if yes {
                Answer::Approve {
                    nonce,
                    acknowledged: false,
                    edited: None,
                    remember: None,
                }
            } else {
                Answer::Reject {
                    reason: "no".into(),
                }
            }
        })
    }
}

/// A login source that gives one answer and notes how the login ended.
struct Source {
    answer: Option<LoginAnswer>,
    ended: Arc<Mutex<Option<bool>>>,
}

impl LoginSource for Source {
    fn ask<'a>(&'a mut self) -> BoxFuture<'a, LoginAnswer> {
        let answer = self.answer.take().unwrap_or(LoginAnswer::Cancelled);
        Box::pin(async move { answer })
    }
    fn finished(&mut self, succeeded: bool) {
        *self.ended.lock().unwrap() = Some(succeeded);
    }
}

pub(super) fn login_call(id: &'static str) -> Reply {
    let input = serde_json::json!({"connection": CONSOLE, "credential_ref": "thor-root"});
    calls(&[(id, "login", input.to_string())])
}

/// Gives every login the same answer; `ended` says how the last one finished.
pub(super) fn give(r: &Rig, password: &str, ended: Arc<Mutex<Option<bool>>>) {
    let password = password.to_owned();
    *r.env.login.lock().unwrap() = Some(Box::new(move || {
        Box::new(Source {
            answer: Some(LoginAnswer::Credentials {
                user: "root".into(),
                password: WriteBytes::secret(password.clone().into_bytes()),
                saved: false,
            }),
            ended: ended.clone(),
        })
    }));
}

/// A console that asks for a login, as a terminal of the device.
fn start(
    replies: Vec<Reply>,
    approve: Vec<bool>,
) -> (Rig, Arc<FakeConsole>, Arc<Mutex<Option<bool>>>) {
    let r = rig_with(replies, Arc::new(Person(Mutex::new(approve.into()))));
    private_endpoint(&r);
    let console = FakeConsole::new().with_login(CANARY);
    let link: Arc<dyn ByteLink> = console.clone();
    r.env
        .terminals
        .attach(CONSOLE, Arc::clone(&link), Box::new(|| {}))
        .expect("attach");
    let session = r.env.terminals.get(CONSOLE).expect("session");
    let mut rx = link.subscribe();
    let feed = Arc::clone(&session);
    r.rt.spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            feed.note_output(&chunk.bytes);
        }
    });
    let model = TermModel::new("thor-a", CONSOLE);
    r.env.sessions.models().insert(Arc::clone(&model));
    r.rt.spawn(run(link, model, Arc::new(AtomicBool::new(false))));
    console.show_entry_prompt();
    let there = r.rt.block_on(async {
        for _ in 0..300 {
            if session.console_state() == ConsoleState::LoginPrompt {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    });
    assert!(there, "the console never showed its login prompt");
    let ended = Arc::new(Mutex::new(None));
    give(&r, CANARY, ended.clone());
    r.bind(CONSOLE);
    (r, console, ended)
}

/// Every file under the session directory, as text, for the canary search.
fn everything_written(r: &Rig) -> String {
    r.env
        .sessions
        .flush("thor-a", time::OffsetDateTime::now_utc())
        .expect("flush");
    let mut all = String::new();
    for entry in std::fs::read_dir(&r.session).expect("dir").flatten() {
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            all.push_str(&text);
        }
    }
    all
}

#[test]
fn login_e2e_the_model_logs_in_and_the_password_goes_nowhere_but_the_console() {
    let (r, console, ended) = start(vec![login_call("l1"), answer()], vec![true]);

    r.send("log in to the board").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("状态：succeeded"), "{}", result.1);
    assert!(result.1.contains("shell_idle"), "{}", result.1);
    assert!(
        String::from_utf8_lossy(&console.written()).contains(CANARY),
        "the password reached the console"
    );
    assert_eq!(*ended.lock().unwrap(), Some(true), "the save offer is told");

    // RL-03: not in the request the model saw, nor in a file of the session.
    let requests = format!("{:?}", r.adapter.requests());
    assert!(!requests.contains(CANARY), "the model never sees it");
    // The reference the model wrote is its own; the user name the person's
    // login gave is not in what came back to it.
    assert!(
        !result.1.contains("root"),
        "nor the user name: {}",
        result.1
    );
    let events = action_events(&r);
    assert!(events.contains(&"action.approved".to_owned()));
    assert!(!everything_written(&r).contains(CANARY), "no file holds it");
}

#[test]
fn login_e2e_a_person_who_says_no_stops_it_before_anything_is_asked_or_typed() {
    let (r, console, ended) = start(vec![login_call("l1"), answer()], vec![false]);
    let before = console.written().len();

    r.send("log in").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(console.written().len(), before, "nothing was typed");
    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：rejected_by_user"),
        "{result:?}"
    );
    assert_eq!(*ended.lock().unwrap(), None, "the login never began");
}

#[test]
fn login_e2e_a_wrong_password_is_an_error_without_a_word_about_it() {
    let (r, _console, ended) = start(vec![login_call("l1"), answer()], vec![true]);
    give(&r, "not-the-password", ended.clone());

    r.send("log in").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：auth_failed"),
        "{result:?}"
    );
    assert!(!result.1.contains("not-the-password"));
    assert_eq!(*ended.lock().unwrap(), Some(false));
}

#[test]
fn login_e2e_away_from_a_login_prompt_it_is_refused_with_the_state() {
    let (r, console, _ended) = start(vec![login_call("l1"), answer()], vec![true]);
    // Get to the shell by hand, then ask the model to log in.
    let session = r.env.terminals.get(CONSOLE).expect("session");
    r.env
        .terminals
        .write_input(CONSOLE, b"root\r".to_vec())
        .expect("user");
    r.env
        .terminals
        .write_input(CONSOLE, format!("{CANARY}\r").into_bytes())
        .expect("password");
    let shell = r.rt.block_on(async {
        for _ in 0..300 {
            if session.console_state() == ConsoleState::ShellIdle {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    });
    assert!(shell, "the console never reached its shell");
    let before = console.written().len();

    r.send("log in").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(console.written().len(), before);
    let result = &tool_results(&r, 1)[0];
    assert!(result.2 && result.1.contains("shell_idle"), "{result:?}");
}

#[test]
fn login_e2e_without_a_credential_store_it_says_so_and_sends_nothing() {
    let (r, console, _ended) = start(vec![login_call("l1"), answer()], vec![true]);
    *r.env.login.lock().unwrap() = None;
    let before = console.written().len();

    r.send("log in").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(console.written().len(), before);
    let result = &tool_results(&r, 1)[0];
    assert!(
        result.2 && result.1.starts_with("错误：unavailable"),
        "{result:?}"
    );
}
