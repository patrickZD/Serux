//! Which items are final answers and which `chat.jsonl` line each one was written
//! as (T159, DESIGN.md 3.6.5).

use crate::events::{Item, ToolState};
use crate::state::State;

fn user(id: u64) -> Item {
    Item::User {
        item_id: id,
        text: "q".into(),
        refs: Vec::new(),
    }
}

fn answer(id: u64, interrupted: bool) -> Item {
    Item::Assistant {
        item_id: id,
        text: "a".into(),
        interrupted,
    }
}

fn call(id: u64) -> Item {
    Item::ToolCall {
        item_id: id,
        call_id: format!("c{id}"),
        name: "read".into(),
        input: String::new(),
        state: ToolState::Done,
        summary: String::new(),
        result: String::new(),
        ask: None,
    }
}

fn state_with(items: Vec<Item>, seqs: &[(u64, u64)]) -> State {
    let mut s = State::new("c1");
    s.items = items;
    s.answer_seqs = seqs.iter().copied().collect();
    s
}

#[test]
fn answers_only_the_last_text_of_a_turn_is_final() {
    // Turn one: text, a call, then the final text. Turn two: one text.
    let s = state_with(
        vec![
            user(1),
            answer(2, false),
            call(3),
            answer(4, false),
            user(5),
            answer(6, false),
        ],
        &[(2, 1), (4, 5), (6, 8)],
    );

    assert_eq!(s.answer_seq(2), None, "text before a call is not final");
    assert_eq!(s.answer_seq(4), Some(5));
    assert_eq!(s.answer_seq(6), Some(8));
}

#[test]
fn answers_an_interrupted_text_an_unbound_one_and_other_items_are_not_final() {
    let s = state_with(
        vec![user(1), answer(2, true), user(3), answer(4, false), call(5)],
        &[(2, 1)],
    );

    assert_eq!(s.answer_seq(2), None, "interrupted");
    assert_eq!(s.answer_seq(4), None, "no line recorded for it");
    assert_eq!(s.answer_seq(1), None, "a user message");
    assert_eq!(s.answer_seq(99), None, "no such item");
}

#[test]
fn answers_lists_every_final_answer_with_its_line() {
    let s = state_with(
        vec![user(1), answer(2, false), call(3), answer(4, false)],
        &[(2, 1), (4, 5)],
    );

    assert_eq!(s.answers(), vec![(4, 5)]);
}

#[test]
fn answers_the_items_of_a_completed_message_take_the_line_it_was_written_as() {
    let mut s = State::new("c1");
    s.items = vec![user(1), answer(2, false), answer(3, false)];
    s.pending_answers = vec![2, 3];

    s.bind_answers(7);

    assert_eq!(s.answer_seqs.get(&2), Some(&7));
    assert_eq!(s.answer_seqs.get(&3), Some(&7));
    assert!(s.pending_answers.is_empty());
}
