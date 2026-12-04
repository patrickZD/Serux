//! `update_todos` input checks (DESIGN.md 4.9.17 (e), AC-223): a list that is out
//! of range is refused with the name of the field and the old list stays.

use serde_json::{json, Value};

use super::{parse_update_todos, TodoStatus, TODO_MAX_ITEMS, TODO_TEXT_MAX_CHARS};

fn refused(input: Value) -> String {
    parse_update_todos(&input).expect_err("refused").0
}

fn item(id: &str, text: &str, status: &str) -> Value {
    json!({"id": id, "content": text, "status": status})
}

#[test]
fn a_list_is_read_in_order_with_its_statuses() {
    let call = parse_update_todos(&json!({"todos": [
        item("a", "Check link", "completed"),
        item("b", "Read logs", "in_progress"),
        item("c", "Report", "pending"),
    ]}))
    .unwrap();
    let statuses: Vec<_> = call.todos.iter().map(|t| t.status).collect();
    assert_eq!(
        statuses,
        [
            TodoStatus::Completed,
            TodoStatus::InProgress,
            TodoStatus::Pending
        ]
    );
    assert_eq!(call.todos[1].content, "Read logs");
}

#[test]
fn an_empty_list_clears_the_tasks() {
    assert!(parse_update_todos(&json!({"todos": []}))
        .unwrap()
        .todos
        .is_empty());
}

#[test]
fn more_than_the_limit_is_refused() {
    let many: Vec<Value> = (0..=TODO_MAX_ITEMS)
        .map(|i| item(&i.to_string(), "x", "pending"))
        .collect();
    assert!(refused(json!({ "todos": many })).contains("todos"));
}

#[test]
fn a_long_text_is_refused_by_field_name() {
    let long = "x".repeat(TODO_TEXT_MAX_CHARS + 1);
    let why = refused(json!({"todos": [item("a", &long, "pending")]}));
    assert!(why.contains("todos[1].content"), "{why}");
    assert!(!why.contains("xxxx"), "the value is never echoed");
}

#[test]
fn a_blank_text_is_refused() {
    assert!(refused(json!({"todos": [item("a", "  ", "pending")]})).contains("todos[1].content"));
}

#[test]
fn a_repeated_id_is_refused() {
    let why = refused(json!({"todos": [item("a", "x", "pending"), item("a", "y", "pending")]}));
    assert!(why.contains("todos[2].id"), "{why}");
}

#[test]
fn two_tasks_in_progress_are_refused() {
    let why =
        refused(json!({"todos": [item("a", "x", "in_progress"), item("b", "y", "in_progress")]}));
    assert!(why.contains("in_progress"), "{why}");
}

#[test]
fn an_unknown_status_is_refused() {
    assert!(refused(json!({"todos": [item("a", "x", "done")]})).contains("todos[1].status"));
}

#[test]
fn an_unknown_field_is_refused() {
    assert!(parse_update_todos(&json!({"todos": [], "merge": true})).is_err());
    let mut bad = item("a", "x", "pending");
    bad["owner"] = json!("me");
    assert!(parse_update_todos(&json!({"todos": [bad]})).is_err());
}
