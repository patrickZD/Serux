//! T186, DESIGN.md 4.9.17 (f), AC-224: a side question sees the finished round
//! trips of the main conversation and changes none of its record. Its only
//! trace in the main conversation's files is `side_question.asked`, written
//! before the request, with a size and no text. Only the model is scripted.
//!
//! A child of `ai_commands::tests`, so it reuses the rig.

use serux_agent::EventBody;
use serux_llm::Reply;

use super::{answer, has, private_endpoint, rig, Collect, Rig};
use crate::aside_chat::{AsideChat, AsideError};

const SECRET: &str = "sk-live-123456";

fn dir_file(r: &Rig, name: &str) -> Vec<u8> {
    let dir = r.conversation_dir().expect("a conversation is open");
    std::fs::read(dir.join(name)).unwrap_or_default()
}

fn ask(
    r: &Rig,
    aside: &AsideChat,
    question: &str,
    events: &Collect,
) -> Result<serux_agent::Snapshot, AsideError> {
    let parts = r.ai.aside_parts(&r.key()).expect("an open tab");
    aside.ask(parts, question.to_owned(), false, Box::new(events.clone()))
}

fn finished(events: &Collect) -> bool {
    has(&events.0.lock().unwrap(), |b| {
        matches!(b, EventBody::TurnCompleted { .. })
    })
}

fn wait(r: &Rig, events: &Collect) -> bool {
    r.rt.block_on(async {
        for _ in 0..3000 {
            if finished(events) {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        false
    })
}

#[test]
fn aside_sees_the_finished_history_and_leaves_the_record_as_it_was() {
    let r = rig(vec![answer(), answer()]);
    private_endpoint(&r);
    r.send("first question").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1));
    let (chat, meta) = (dir_file(&r, "chat.jsonl"), dir_file(&r, "meta.json"));
    let aside = AsideChat::default();
    let events = Collect::default();

    ask(&r, &aside, &format!("why? {SECRET}"), &events).expect("started");
    assert!(wait(&r, &events));

    let req = &r.adapter.requests()[1];
    let sent = format!("{:?}", req.history);
    assert!(sent.contains("first question"), "the finished round trip");
    assert!(sent.contains("why?"), "the question");
    assert!(!sent.contains(SECRET), "redacted before it left");
    assert_eq!(
        dir_file(&r, "chat.jsonl"),
        chat,
        "chat.jsonl is byte for byte the same"
    );
    assert_eq!(
        dir_file(&r, "meta.json"),
        meta,
        "meta.json is byte for byte the same"
    );
    let types = r.audit_types();
    assert_eq!(
        types.iter().filter(|t| *t == "side_question.asked").count(),
        1
    );
    assert_eq!(
        types.iter().filter(|t| *t == "llm.request").count(),
        1,
        "only the main question has an llm.request"
    );
}

#[test]
fn aside_audit_has_a_size_and_no_text_and_the_main_request_is_unchanged() {
    let r = rig(vec![answer(), answer(), answer()]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1));
    let aside = AsideChat::default();
    let events = Collect::default();
    ask(&r, &aside, "secret question text", &events).unwrap();
    assert!(wait(&r, &events));

    let asked = r
        .lines("events.jsonl")
        .into_iter()
        .find(|l| l["type"] == "side_question.asked")
        .expect("audited");
    assert_eq!(asked["payload"]["question_chars"], 20);
    assert_eq!(asked["payload"]["origin"], "aside");
    assert!(!asked.to_string().contains("secret question text"));

    r.send("second").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 2));
    let next = format!("{:?}", r.adapter.requests()[2].history);
    assert!(
        !next.contains("secret question text"),
        "the main history has no side question"
    );
}

#[test]
fn aside_without_a_main_conversation_is_refused() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    let aside = AsideChat::default();
    let refused = ask(&r, &aside, "anything", &Collect::default());
    assert!(
        matches!(refused, Err(AsideError::NoConversation)),
        "{refused:?}"
    );
}

#[test]
fn aside_one_at_a_time() {
    let r = rig(vec![answer(), Reply::Hang(vec![])]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1));
    let aside = AsideChat::default();
    ask(&r, &aside, "one", &Collect::default()).unwrap();
    let second = ask(&r, &aside, "two", &Collect::default());
    assert!(matches!(second, Err(AsideError::Busy)), "{second:?}");
    aside.stop();
}

#[test]
fn aside_a_named_execution_tool_is_not_offered_and_nothing_runs() {
    let call = super::ai_exec_e2e::calls(&[(
        "c1",
        "run_command",
        r#"{"connection":"ssh:10-0-0-1","command":"ls","purpose":"p","expected_effect":"e"}"#
            .to_owned(),
    )]);
    let r = rig(vec![answer(), call, answer()]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1));
    let aside = AsideChat::default();
    let events = Collect::default();
    ask(&r, &aside, "run ls", &events).unwrap();
    assert!(wait(&r, &events));

    let items = aside.current().expect("the question").snapshot().items;
    let refused = items.iter().any(|i| {
        matches!(i, serux_agent::Item::ToolCall { name, state, .. }
            if name == "run_command" && *state == serux_agent::events::ToolState::Failed)
    });
    assert!(refused, "{items:?}");
    let types = r.audit_types();
    assert!(
        !types
            .iter()
            .any(|t| t.starts_with("action.") || t == "command.sent"),
        "nothing reached the device: {types:?}"
    );
    let names: Vec<_> = r.adapter.requests()[1]
        .tools
        .iter()
        .map(|t| t.name)
        .collect();
    assert!(!names.contains(&"run_command"), "{names:?}");
}

#[test]
fn aside_stopping_the_main_turn_stops_the_side_question_too() {
    let r = rig(vec![answer(), Reply::Hang(vec![])]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1));
    let aside = AsideChat::default();
    let events = Collect::default();
    ask(&r, &aside, "slow", &events).unwrap();
    assert!(r.rt.block_on(async {
        for _ in 0..3000 {
            if r.adapter.requests().len() == 2 {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        false
    }));

    aside.stop();

    assert!(r.rt.block_on(async {
        for _ in 0..3000 {
            let stopped = has(&events.0.lock().unwrap(), |b| {
                matches!(b, EventBody::TurnStopped { .. })
            });
            if stopped {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        false
    }));
}
