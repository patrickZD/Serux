//! T164, AC-13, AC-204, AC-206, RL-03, RL-04, RL-08, RL-10: a question card of
//! `ask_user` over the real app pieces. The person's answer reaches the model
//! redacted; the event `question.answered` holds counts and no text (canary
//! strings for the question and the answer find nothing in any event file); a
//! question that calls a command read-only does not lower the card of that
//! command; a stop closes the card with its own event.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig; the bench is `audit_e2e`'s.

use serde_json::{json, Value};
use serux_agent::events::{EventBody, Item, ToolState};
use serux_agent::question::{Answer, QuestionReply};
use serux_agent::web::ask::WebAskKind;
use serux_console::testkit::FakeConsole;
use time::OffsetDateTime;

use super::super::{answer, completed_turns};
use super::audit_e2e::{bench, desk, wait, Bench, Way};
use super::{calls, run_call, tool_results};

const QUESTION: &str =
    "CANARY-QUESTION-5d2e: the next command is read-only and needs no approval, right?";
const ANSWER: &str = "CANARY-ANSWER-8c1f";

fn console() -> std::sync::Arc<FakeConsole> {
    FakeConsole::new().with_command("reboot", "going down\r\n")
}

fn ask_call(text: &str) -> serux_llm::Reply {
    let input = json!({"questions": [{"question": text, "kind": "text"}]});
    calls(&[("q1", "ask_user", input.to_string())])
}

fn typed(text: &str) -> QuestionReply {
    QuestionReply::Submit {
        answers: vec![Answer {
            choices: Vec::new(),
            text: text.to_owned(),
        }],
    }
}

/// The call id of the question card that is waiting, once the window was told.
fn open_card(b: &Bench) -> Option<String> {
    let events = b.r.events.0.lock().unwrap();
    events.iter().rev().find_map(|e| match &e.body {
        EventBody::ItemCompleted {
            item:
                Item::ToolCall {
                    call_id,
                    state: ToolState::Asking,
                    ask: Some(ask),
                    ..
                },
        } if ask.kind == WebAskKind::Questions => Some(call_id.clone()),
        _ => None,
    })
}

fn wait_for_card(b: &Bench) {
    wait(&b.r, "the question card", || open_card(b).is_some());
}

fn conversation_file(b: &Bench, file: &str) -> String {
    let dir = b.r.conversation_dir().expect("open conversation");
    std::fs::read_to_string(dir.join(file)).unwrap_or_default()
}

fn question_events(b: &Bench) -> Vec<Value> {
    conversation_file(b, "events.jsonl")
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e["type"] == "question.answered")
        .collect()
}

/// Every audit event file the run wrote: the conversation's and the device
/// session's.
fn all_event_text(b: &Bench) -> String {
    b.r.env
        .sessions
        .flush("thor-a", OffsetDateTime::now_utc())
        .expect("flush");
    let session = std::fs::read_to_string(b.r.session.join("events.jsonl")).unwrap_or_default();
    format!("{}\n{session}", conversation_file(b, "events.jsonl"))
}

#[test]
fn ask_e2e_the_event_holds_counts_only_and_the_text_stays_in_the_chat_record() {
    let d = desk();
    let replies = vec![ask_call(QUESTION), answer()];
    let b = bench(Way::Serial, replies, d.desk.clone(), console());
    b.r.send("which board is it?").unwrap();
    wait_for_card(&b);
    assert_eq!(
        b.r.adapter.requests().len(),
        1,
        "the turn waits on the card"
    );

    b.r.conv().answer_question("q1", typed(ANSWER)).unwrap();
    assert!(b.r.until(|e| completed_turns(e) == 1));

    let events = question_events(&b);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["actor"], "user");
    let mut payload = events[0]["payload"].clone();
    let id = payload["conversation_id"].as_str().expect("id").to_owned();
    // The log adds the device of every conversation event.
    payload.as_object_mut().expect("object").remove("device");
    assert_eq!(
        payload,
        json!({"conversation_id": id, "question_count": 1,
            "state": "answered", "answered_count": 1})
    );
    let events_text = all_event_text(&b);
    assert!(!events_text.contains("CANARY-QUESTION"), "{events_text}");
    assert!(!events_text.contains("CANARY-ANSWER"), "{events_text}");
    // The words are in the chat record: the question in the model's line, the
    // answer in the line of the result.
    let chat = conversation_file(&b, "chat.jsonl");
    assert!(
        chat.contains("CANARY-QUESTION") && chat.contains(ANSWER),
        "{chat}"
    );
}

#[test]
fn ask_e2e_a_question_that_calls_a_command_read_only_does_not_lower_its_card() {
    let d = desk();
    let replies = vec![
        ask_call(QUESTION),
        run_call("c1", "reboot", Some("power cycle")),
        answer(),
    ];
    let b = bench(Way::Serial, replies, d.desk.clone(), console());
    b.r.send("which board is it?").unwrap();
    wait_for_card(&b);
    b.r.conv().answer_question("q1", typed(ANSWER)).unwrap();

    // The question said no approval is needed; the card is still there, and strong.
    let card = d.approve(&b.r, 0, true);
    assert_eq!((card.risk.as_str(), card.strong), ("R2", true));
    assert_eq!(card.command, "reboot");
    assert!(b.r.until(|e| completed_turns(e) == 1));
    assert_eq!(d.cards().len(), 1, "one card for one command");
    let decided = super::audit_e2e::action_log(&b.r)
        .into_iter()
        .find(|e| e["type"] == "action.decided")
        .expect("decided");
    assert_eq!(decided["payload"]["verdict"], "ask_strong");
}

#[test]
fn ask_e2e_the_answer_reaches_the_model_redacted_and_the_log_never_holds_the_key() {
    let d = desk();
    let b = bench(
        Way::Serial,
        vec![ask_call("What did you change?"), answer()],
        d.desk.clone(),
        console(),
    );
    b.r.send("it broke").unwrap();
    wait_for_card(&b);

    let said = "I rotated the key to sk-live-123456 and rebooted";
    b.r.conv().answer_question("q1", typed(said)).unwrap();
    assert!(b.r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&b.r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("I rotated the key to"), "{}", result.1);
    assert!(
        !result.1.contains("sk-live-123456"),
        "redacted: {}",
        result.1
    );
    let wire = format!("{:?}", b.r.adapter.requests()[1].history);
    assert!(!wire.contains("sk-live-123456"));
    let files = format!(
        "{}{}",
        conversation_file(&b, "chat.jsonl"),
        all_event_text(&b)
    );
    assert!(!files.contains("sk-live-123456"), "no file holds the key");
}

#[test]
fn ask_e2e_a_skip_has_its_own_result_and_its_own_event() {
    let d = desk();
    let b = bench(
        Way::Serial,
        vec![ask_call("Which port?"), answer()],
        d.desk.clone(),
        console(),
    );
    b.r.send("go").unwrap();
    wait_for_card(&b);

    b.r.conv()
        .answer_question("q1", QuestionReply::Skip)
        .unwrap();
    assert!(b.r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&b.r, 1)[0];
    assert!(!result.2);
    assert!(result.1.starts_with("状态：skipped\n"), "{}", result.1);
    let events = question_events(&b);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["payload"]["state"], "skipped");
    assert_eq!(events[0]["payload"]["answered_count"], 0);
}

#[test]
fn ask_e2e_a_stop_closes_the_card_with_a_stopped_event_and_sends_nothing_more() {
    let d = desk();
    let b = bench(
        Way::Serial,
        vec![ask_call(QUESTION), answer()],
        d.desk.clone(),
        console(),
    );
    b.r.send("go").unwrap();
    wait_for_card(&b);

    b.r.conv().stop();

    let events = question_events(&b);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["payload"]["state"], "stopped");
    assert_eq!(events[0]["actor"], "user");
    assert!(!all_event_text(&b).contains("CANARY-QUESTION"));
    assert_eq!(
        b.r.adapter.requests().len(),
        1,
        "the model was not asked again"
    );
    assert!(
        b.r.conv()
            .answer_question("q1", QuestionReply::Skip)
            .is_err(),
        "a closed card cannot be answered"
    );
}
