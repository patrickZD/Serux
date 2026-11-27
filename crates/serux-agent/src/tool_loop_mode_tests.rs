//! The notice of a permission mode switch (T141, DESIGN.md 4.8.1, 4.13.3): the
//! model learns of it with the next user message, and neither the system prompt
//! nor the tool list changes.

use super::*;

fn first_text(message: &serux_llm::WireMessage) -> String {
    match &message.blocks[0] {
        ContentBlock::Text(t) => t.as_str().to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn texts(message: &serux_llm::WireMessage) -> Vec<String> {
    message
        .blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text(t) => Some(t.as_str().to_owned()),
            _ => None,
        })
        .collect()
}

fn run_two_turns(switch_to: Option<&str>) -> Env {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first");
    assert!(e.until_event(completed));
    if let Some(to) = switch_to {
        assert!(e.conv.note_mode(to));
    }
    e.send("second");
    assert!(e.until(|| e.requests().len() == 2));
    e
}

#[test]
fn mode_notice_goes_in_front_of_the_next_user_message_only() {
    let e = run_two_turns(Some("observe"));
    let second = &e.requests()[1];
    let user = second.history.last().unwrap();
    let parts = texts(user);
    assert_eq!(parts.len(), 2, "{parts:?}");
    assert!(parts[0].starts_with("<serux_context>\n"), "{}", parts[0]);
    assert!(parts[0].contains("observe"));
    assert!(parts[1].contains("second"));
    // The earlier messages are not touched (the cached prefix stays).
    assert!(first_text(&second.history[0]).contains("first"));
}

#[test]
fn mode_notice_is_not_repeated_on_the_message_after() {
    let e = run_two_turns(Some("ask"));
    e.send("third");
    // `env` has two scripted answers only; the third request still goes out.
    assert!(e.until(|| e.requests().len() == 3));
    let user = e.requests()[2].history.last().unwrap().clone();
    assert_eq!(texts(&user).len(), 1);
}

#[test]
fn mode_notice_leaves_the_system_prompt_and_the_tool_list_as_they_were() {
    let plain = run_two_turns(None);
    let switched = run_two_turns(Some("observe"));
    for i in 0..2 {
        let (a, b) = (&plain.requests()[i], &switched.requests()[i]);
        assert_eq!(a.system, b.system, "request {i}");
        assert!(!a.tools.is_empty());
        assert_eq!(
            format!("{:?}", a.tools).into_bytes(),
            format!("{:?}", b.tools).into_bytes(),
            "tool list bytes of request {i}"
        );
    }
}

#[test]
fn mode_notice_for_a_name_that_is_not_a_mode_is_refused() {
    let e = env(vec![]);
    assert!(!e.conv.note_mode("yolo"));
    assert!(!e.conv.note_mode(""));
}

#[test]
fn mode_notice_is_not_part_of_the_record_of_the_message() {
    let e = run_two_turns(Some("auto"));
    let chat = e.rig.chat.lock().unwrap();
    let out: Vec<&Value> = chat
        .iter()
        .filter(|(k, _)| k == "out")
        .map(|(_, b)| b)
        .collect();
    assert_eq!(out.len(), 2);
    let second = out[1]["messages"][0]["content"].as_array().unwrap();
    assert_eq!(second.len(), 1, "the `out` line holds the message as typed");
}
