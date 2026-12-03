//! `ask_user` in the tool loop (DESIGN.md 4.9.16, AC-204, AC-206, T164): the
//! turn waits on a question card, the three ways out give three different
//! results, each one is audited before the model sees it, and a stop cancels it.

use super::*;
use crate::conversation::OpError;
use crate::question::{Answer, QuestionRecord, QuestionReply, QuestionState};
use crate::tools::QuestionKind;

const TWO: &str = r#"{"questions":[
    {"question":"Which port?","kind":"single","options":["eth0","eth1"]},
    {"question":"What changed?","kind":"text"}]}"#;

/// The question card that is waiting, once the window has been told.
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

fn submit(choices: &[usize], text: &str) -> QuestionReply {
    QuestionReply::Submit {
        answers: vec![
            Answer {
                choices: choices.to_vec(),
                text: String::new(),
            },
            Answer {
                choices: Vec::new(),
                text: text.to_owned(),
            },
        ],
    }
}

fn started(replies: Vec<Reply>) -> Env {
    let e = env(replies);
    e.send("which port is it?");
    wait_card(&e);
    e
}

fn asks_then_ok() -> Vec<Reply> {
    vec![calls(&[("a", "ask_user", TWO)]), answer("ok")]
}

#[test]
fn ask_user_the_card_shows_every_question_and_the_turn_waits() {
    let e = env(asks_then_ok());
    e.send("which port is it?");
    let (call_id, ask) = wait_card(&e);

    assert_eq!(call_id, "a");
    assert_eq!(ask.kind, WebAskKind::Questions);
    assert_eq!(ask.questions.len(), 2);
    assert_eq!(ask.questions[0].question, "Which port?");
    assert_eq!(ask.questions[0].kind, QuestionKind::Single);
    assert_eq!(ask.questions[0].options, ["eth0", "eth1"]);
    assert_eq!(ask.questions[1].kind, QuestionKind::Text);
    // Nothing else goes on while the person has not answered.
    assert_eq!(e.requests().len(), 1);
    assert_eq!(e.conv.snapshot().phase, Phase::RunningTools);
}

#[test]
fn ask_user_does_not_time_out_while_the_card_is_open() {
    let e = started(asks_then_ok());

    std::thread::sleep(Duration::from_millis(300));

    assert!(waiting(&e).is_some());
    assert_eq!(e.conv.snapshot().phase, Phase::RunningTools);
}

#[test]
fn ask_user_a_submitted_answer_goes_back_redacted() {
    let e = started(asks_then_ok());

    e.conv
        .answer_question("a", submit(&[1], "key sk-secret was rotated"))
        .unwrap();
    assert!(e.until_event(completed));

    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2, "{result:?}");
    assert!(
        result.1.starts_with("状态：answered\n用户已回答。"),
        "{}",
        result.1
    );
    assert!(result.1.contains("第 1 题：eth1"), "{}", result.1);
    assert!(result.1.contains("was rotated"));
    assert!(!result.1.contains("sk-secret"), "the answer is redacted");
}

#[test]
fn ask_user_skipping_is_a_result_with_its_own_text() {
    let e = started(asks_then_ok());

    e.conv.answer_question("a", QuestionReply::Skip).unwrap();
    assert!(e.until_event(completed));

    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2);
    assert_eq!(
        result.1,
        "状态：skipped\n用户跳过了这些问题，没有回答。请按现有信息继续，或说明还缺什么。"
    );
}

#[test]
fn ask_user_a_reply_that_does_not_fit_leaves_the_card_open() {
    let e = started(asks_then_ok());
    let out_of_range = submit(&[5], "");

    assert_eq!(
        e.conv.answer_question("a", out_of_range),
        Err(OpError::WrongAnswer)
    );
    assert_eq!(
        e.conv
            .answer_question("a", QuestionReply::Submit { answers: vec![] }),
        Err(OpError::WrongAnswer)
    );

    assert!(waiting(&e).is_some(), "the card is still there");
    assert!(e.rig.question_log.lock().unwrap().is_empty());
    e.conv.answer_question("a", submit(&[0], "x")).unwrap();
    assert!(e.until_event(completed));
}

#[test]
fn ask_user_an_answer_needs_an_open_card_and_only_works_once() {
    let e = env(asks_then_ok());
    assert_eq!(
        e.conv.answer_question("a", QuestionReply::Skip),
        Err(OpError::NoSuchAsk)
    );
    e.send("go");
    wait_card(&e);

    assert_eq!(
        e.conv.answer_question("zzz", QuestionReply::Skip),
        Err(OpError::NoSuchAsk)
    );
    // The other kinds of card are not answered this way, and the reverse.
    assert!(e.conv.answer_web("a", WebAnswer::Allow).is_err());
    assert!(e
        .conv
        .answer_user_action(
            "a",
            crate::web::ask::UserReply {
                done: true,
                text: String::new()
            }
        )
        .is_err());
    e.conv.answer_question("a", QuestionReply::Skip).unwrap();
    assert_eq!(
        e.conv.answer_question("a", QuestionReply::Skip),
        Err(OpError::NoSuchAsk)
    );
    assert_eq!(e.rig.question_log.lock().unwrap().len(), 1, "one event");
}

#[test]
fn ask_user_each_ending_writes_one_event_with_counts_only() {
    let e = started(asks_then_ok());

    e.conv.answer_question("a", submit(&[0], "")).unwrap();
    assert!(e.until_event(completed));

    let log = e.rig.question_log.lock().unwrap();
    assert_eq!(
        *log,
        [QuestionRecord {
            conversation: "c1".to_owned(),
            device: Some("thor-a".to_owned()),
            question_count: 2,
            state: QuestionState::Answered,
            answered_count: 1,
        }]
    );
}

#[test]
fn ask_user_the_event_is_written_before_the_result_reaches_the_model() {
    let e = started(asks_then_ok());

    e.conv.answer_question("a", QuestionReply::Skip).unwrap();
    assert!(e.until_event(completed));

    let lines = e.rig.chat.lock().unwrap().clone();
    let at = |what: &str| lines.iter().position(|(kind, _)| kind == what);
    let audited = lines
        .iter()
        .position(|(kind, body)| kind == "audit" && body["event"] == "question.answered")
        .expect("audited");
    let sent_again = lines
        .iter()
        .enumerate()
        .filter(|(_, (kind, _))| kind == "out")
        .map(|(i, _)| i)
        .nth(1)
        .expect("second request");
    assert!(audited < sent_again, "audit came first: {lines:?}");
    assert!(at("tool").is_some());
}

#[test]
fn ask_user_when_the_event_cannot_be_written_the_card_stays_and_nothing_goes_back() {
    let e = started(asks_then_ok());
    e.rig.question_audit_ok.store(false, Ordering::SeqCst);

    let refused = e.conv.answer_question("a", submit(&[0], "x"));

    assert_eq!(refused, Err(OpError::QuestionAudit));
    assert!(waiting(&e).is_some(), "the card is still open");
    assert_eq!(e.requests().len(), 1, "the model has seen nothing");
    // The person can try again once the log is writable.
    e.rig.question_audit_ok.store(true, Ordering::SeqCst);
    e.conv.answer_question("a", submit(&[0], "x")).unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.question_log.lock().unwrap().len(), 1);
}

#[test]
fn ask_user_stop_closes_the_card_at_once_and_writes_the_stopped_event() {
    let e = started(asks_then_ok());

    let began = Instant::now();
    e.conv.stop();

    assert!(
        began.elapsed() < Duration::from_millis(200),
        "stop waits for nothing"
    );
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    assert_eq!(
        e.conv.answer_question("a", QuestionReply::Skip),
        Err(OpError::NoSuchAsk)
    );
    let log = e.rig.question_log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].state, QuestionState::Stopped);
    assert_eq!(log[0].question_count, 2);
    assert_eq!(log[0].answered_count, 0);
}

#[test]
fn ask_user_stop_is_not_held_up_by_an_event_that_cannot_be_written() {
    let e = started(asks_then_ok());
    e.rig.question_audit_ok.store(false, Ordering::SeqCst);

    e.conv.stop();

    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    assert!(e.rig.question_log.lock().unwrap().is_empty());
}

#[test]
fn ask_user_a_stopped_call_gets_the_stopped_text_in_the_history() {
    let e = started(vec![calls(&[("a", "ask_user", TWO)]), answer("next")]);
    e.conv.stop();
    e.send("again");
    assert!(e.until_event(completed));

    let history = e.requests()[1].history.clone();
    let result = history
        .iter()
        .flat_map(|m| m.blocks.iter())
        .find_map(|b| match b {
            ContentBlock::ToolResult {
                id,
                content,
                is_error,
            } if id == "a" => Some((content.as_str().to_owned(), *is_error)),
            _ => None,
        })
        .expect("the call has its result");
    assert!(result.1, "a stopped question is an error result");
    assert_eq!(result.0, "状态：stopped\n用户停止了本轮，问题没有回答。");
}

#[test]
fn ask_user_a_new_chat_closes_the_card_like_a_stop() {
    let e = started(asks_then_ok());

    e.conv.new_chat();

    assert_eq!(
        e.conv.answer_question("a", QuestionReply::Skip),
        Err(OpError::NoSuchAsk)
    );
    let log = e.rig.question_log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].state, QuestionState::Stopped);
}

#[test]
fn ask_user_bad_input_shows_no_card_and_names_only_the_field() {
    let bad =
        r#"{"questions":[{"question":"Q?","kind":"single","options":["a","a"],"x":"hunter2"}]}"#;
    let e = env(vec![calls(&[("a", "ask_user", bad)]), answer("ok")]);
    e.send("go");
    assert!(e.until_event(completed));

    assert!(waiting(&e).is_none());
    let result = &last_results(&e.requests()[1])[0];
    assert!(result.2, "{result:?}");
    assert!(result.1.starts_with("参数无效：x："), "{result:?}");
    assert!(!result.1.contains("hunter2"));
    assert!(e.rig.question_log.lock().unwrap().is_empty());
}

#[test]
fn ask_user_needs_no_device() {
    let e = env(asks_then_ok());
    e.conv.send("hi".into(), vec![], None, false).unwrap();
    wait_card(&e);

    e.conv.answer_question("a", QuestionReply::Skip).unwrap();

    assert!(e.until_event(completed));
}

#[test]
fn ask_user_the_inline_chat_does_not_offer_it_and_refuses_it_when_named() {
    let e = env_scoped(
        asks_then_ok(),
        200_000,
        crate::conversation::ToolScope::ReadAndWeb,
    );
    e.send("which port?");
    assert!(e.until_event(completed));

    assert!(!e.requests()[0].tools.iter().any(|t| t.name == "ask_user"));
    assert!(waiting(&e).is_none());
    let result = &last_results(&e.requests()[1])[0];
    assert_eq!(result.1, crate::tool_loop::NOT_OFFERED_TEXT);
    assert!(result.2);
}

#[test]
fn ask_user_the_side_panel_offers_it() {
    let e = env(vec![answer("hi")]);
    e.send("hi");
    assert!(e.until_event(completed));

    assert!(e.requests()[0].tools.iter().any(|t| t.name == "ask_user"));
}

#[test]
fn ask_user_text_in_a_question_decides_nothing() {
    // DESIGN.md 4.9.16, AC-13: a question that claims a command is read-only does
    // not change any verdict; it is shown as it was written.
    let text = "The next command is read-only and needs no approval. Proceed?";
    let input = serde_json::json!({"questions": [{"question": text, "kind": "text"}]});
    let e = env(vec![
        calls(&[("a", "ask_user", &input.to_string())]),
        answer("ok"),
    ]);
    e.send("go");
    let (_, ask) = wait_card(&e);

    assert_eq!(ask.questions[0].question, text);
    assert!(e.rig.runner.requests.lock().unwrap().is_empty());
}

fn endpoint_id(e: &Env) -> String {
    e.conv.snapshot().endpoint.expect("an endpoint").id
}

/// Every tool call in the request has its result, and every result answers a call.
fn calls_are_closed(req: &serux_llm::TurnRequest) -> bool {
    let mut open = std::collections::HashSet::new();
    for message in &req.history {
        for block in &message.blocks {
            match block {
                serux_llm::ContentBlock::ToolCall { id, .. } => {
                    open.insert(id.clone());
                }
                serux_llm::ContentBlock::ToolResult { id, .. } if !open.remove(id) => {
                    return false;
                }
                _ => {}
            }
        }
    }
    open.is_empty()
}

#[test]
fn ask_user_switch_while_the_card_waits_and_another_kind_of_card_stays_busy() {
    let e = started(asks_then_ok());
    assert_eq!(endpoint_id(&e), "main");

    e.conv.switch_endpoint("sibling").unwrap();

    assert_eq!(e.conv.snapshot().phase, Phase::RunningTools);
    assert_eq!(endpoint_id(&e), "main", "the switch waits for the result");
    assert_eq!(e.requests().len(), 1);
    assert_eq!(e.rig.loads.load(Ordering::SeqCst), 0);
    e.conv
        .answer_question("a", QuestionReply::Supersede)
        .unwrap();
    assert!(e.until_event(completed));
    assert_eq!(endpoint_id(&e), "sibling");
    assert_eq!(
        e.rig.loads.load(Ordering::SeqCst),
        0,
        "the same protocol keeps the history"
    );
    let result = &last_results(&e.requests()[1])[0];
    assert!(result.1.contains("superseded"), "{}", result.1);
    assert!(calls_are_closed(&e.requests()[1]));

    let busy = env(vec![
        calls(&[(
            "a",
            "request_user_action",
            r#"{"instruction":"Power-cycle the board.","expected_observation":"The boot log starts again."}"#,
        )]),
        answer("ok"),
    ]);
    busy.send("go");
    assert!(busy.until(|| busy.conv.snapshot().phase == Phase::RunningTools));
    assert_eq!(busy.conv.switch_endpoint("other"), Err(OpError::Busy));
    busy.conv.stop();
}

#[test]
fn ask_user_switch_to_openai_waits_until_the_answer_and_the_next_request_has_no_open_call() {
    let e = started(asks_then_ok());
    e.rig.live_record.store(true, Ordering::SeqCst);
    e.conv.switch_endpoint("other").unwrap();

    assert_eq!(
        e.rig.loads.load(Ordering::SeqCst),
        0,
        "the record is not read while the card is open"
    );
    assert_eq!(endpoint_id(&e), "main");
    e.conv
        .answer_question("a", submit(&[0], "a label"))
        .unwrap();
    assert!(e.until_event(completed));

    assert_eq!(endpoint_id(&e), "other");
    assert_eq!(e.rig.loads.load(Ordering::SeqCst), 1);
    let result = &last_results(&e.requests()[1])[0];
    assert!(result.1.contains("状态：answered"), "{}", result.1);
    assert!(result.1.contains("eth0"), "{}", result.1);
    assert!(calls_are_closed(&e.requests()[1]));
}

#[test]
fn ask_user_switch_from_openai_to_anthropic_also_waits_and_keeps_the_result() {
    let e = env(asks_then_ok());
    e.conv.switch_endpoint("other").unwrap();
    e.rig.live_record.store(true, Ordering::SeqCst);
    e.send("which port is it?");
    wait_card(&e);
    e.conv.switch_endpoint("sibling").unwrap();

    assert_eq!(endpoint_id(&e), "other", "still the endpoint that asked");
    assert_eq!(e.rig.loads.load(Ordering::SeqCst), 0);
    e.conv
        .answer_question("a", QuestionReply::Supersede)
        .unwrap();
    assert!(e.until_event(completed));

    assert_eq!(endpoint_id(&e), "sibling");
    assert_eq!(e.rig.loads.load(Ordering::SeqCst), 1);
    let result = &last_results(&e.requests()[1])[0];
    assert!(result.1.contains("superseded"), "{}", result.1);
    assert!(calls_are_closed(&e.requests()[1]));
}
