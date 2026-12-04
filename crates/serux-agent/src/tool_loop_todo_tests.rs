//! `update_todos` in the tool loop (DESIGN.md 4.9.17 (e), AC-223): the list is
//! replaced as a whole, `todo.updated` is written before the result returns and
//! holds counts only, and a refused call leaves the old list.

use super::*;
use crate::tools::TodoStatus;

const TWO: &str = r#"{"todos":[
    {"id":"a","content":"Check link","status":"completed"},
    {"id":"b","content":"Read logs","status":"in_progress"}]}"#;

fn result_of(e: &Env) -> (String, bool) {
    let r = last_results(e.requests().last().unwrap());
    (r[0].1.clone(), r[0].2)
}

fn run(call: &str) -> Env {
    let e = env(vec![calls(&[("a", "update_todos", call)]), answer("ok")]);
    e.send("plan it");
    assert!(e.until_event(completed));
    e
}

#[test]
fn a_call_replaces_the_list_and_emits_the_whole_list() {
    let e = run(TWO);
    let list = e.conv.snapshot().todos;
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].status, TodoStatus::InProgress);
    let changed = e
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|ev| matches!(ev.body, EventBody::TodosChanged { .. }))
        .count();
    assert_eq!(changed, 1);
    let (text, is_error) = result_of(&e);
    assert!(!is_error, "{text}");
}

#[test]
fn the_audit_has_counts_and_comes_before_the_result() {
    let e = run(TWO);
    let log = e.rig.todo_log.lock().unwrap().clone();
    assert_eq!(log.len(), 1);
    assert_eq!(
        (
            log[0].total,
            log[0].pending,
            log[0].in_progress,
            log[0].completed
        ),
        (2, 0, 1, 1)
    );
    let kinds = e.rig.kinds();
    let audit = kinds.iter().position(|k| k == "audit").unwrap();
    let tool = kinds.iter().position(|k| k == "tool").unwrap();
    assert!(audit < tool, "{kinds:?}");
}

#[test]
fn a_refused_call_keeps_the_old_list_and_says_which_field() {
    let e = env(vec![
        calls(&[("a", "update_todos", TWO)]),
        calls(&[(
            "b",
            "update_todos",
            r#"{"todos":[{"id":"a","content":"x","status":"done"}]}"#,
        )]),
        answer("ok"),
    ]);
    e.send("plan it");
    assert!(e.until_event(completed));
    assert_eq!(e.conv.snapshot().todos.len(), 2);
    let (text, is_error) = result_of(&e);
    assert!(is_error);
    assert!(text.contains("todos[1].status"), "{text}");
}

#[test]
fn a_failed_audit_leaves_the_list_unchanged() {
    let e = env(vec![calls(&[("a", "update_todos", TWO)]), answer("ok")]);
    e.rig.todo_audit_ok.store(false, Ordering::SeqCst);
    e.send("plan it");
    assert!(e.until_event(completed));
    assert!(e.conv.snapshot().todos.is_empty());
    let (_, is_error) = result_of(&e);
    assert!(is_error);
}

#[test]
fn an_empty_list_clears_it() {
    let e = env(vec![
        calls(&[("a", "update_todos", TWO)]),
        calls(&[("b", "update_todos", r#"{"todos":[]}"#)]),
        answer("ok"),
    ]);
    e.send("plan it");
    assert!(e.until_event(completed));
    assert!(e.conv.snapshot().todos.is_empty());
}
