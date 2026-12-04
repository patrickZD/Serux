//! `update_todos` input (DESIGN.md 4.9.17 (e)). The whole list is sent each time
//! and replaces the old one. Checked by hand like every tool: the reason names
//! the field, never the value. The text comes from the model, so it is shown as
//! plain text and nothing decides on it (RL-04, RL-15).

use std::collections::HashSet;

use serde_json::Value;

use super::args::{only, refuse};
use super::ArgError;

/// Most tasks in the list.
pub const TODO_MAX_ITEMS: usize = 20;
/// Longest task text, in characters.
pub const TODO_TEXT_MAX_CHARS: usize = 200;
/// Longest task id, in characters.
pub const TODO_ID_MAX_CHARS: usize = 40;

/// Where a task stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
}

/// One task of the list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TodoItem {
    pub id: String,
    pub content: String,
    pub status: TodoStatus,
}

/// A checked `update_todos` call: 0 to `TODO_MAX_ITEMS` tasks, at most one in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateTodos {
    pub todos: Vec<TodoItem>,
}

pub fn parse_update_todos(input: &Value) -> Result<UpdateTodos, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    only(fields, &["todos"])?;
    let list = fields
        .get("todos")
        .and_then(Value::as_array)
        .filter(|l| l.len() <= TODO_MAX_ITEMS)
        .ok_or_else(|| refuse("todos", "必填，最多 20 项"))?;
    let mut seen = HashSet::new();
    let mut todos = Vec::with_capacity(list.len());
    for (i, value) in list.iter().enumerate() {
        let todo = parse_item(i + 1, value)?;
        if !seen.insert(todo.id.clone()) {
            return Err(refuse(&format!("todos[{}].id", i + 1), "不能重复"));
        }
        todos.push(todo);
    }
    let active = todos
        .iter()
        .filter(|t| t.status == TodoStatus::InProgress)
        .count();
    if active > 1 {
        return Err(refuse("todos", "同一时间最多一项 in_progress"));
    }
    Ok(UpdateTodos { todos })
}

fn parse_item(n: usize, value: &Value) -> Result<TodoItem, ArgError> {
    let name = |field: &str| format!("todos[{n}].{field}");
    let object = value
        .as_object()
        .ok_or_else(|| refuse(&format!("todos[{n}]"), "必须是对象"))?;
    only(object, &["id", "content", "status"])?;
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && t.chars().count() <= TODO_ID_MAX_CHARS)
        .ok_or_else(|| refuse(&name("id"), "必填，1 到 40 个字符"))?;
    let content = object
        .get("content")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && t.chars().count() <= TODO_TEXT_MAX_CHARS)
        .ok_or_else(|| refuse(&name("content"), "必填，1 到 200 个字符"))?;
    let status = match object.get("status").and_then(Value::as_str) {
        Some("pending") => TodoStatus::Pending,
        Some("in_progress") => TodoStatus::InProgress,
        Some("completed") => TodoStatus::Completed,
        _ => {
            return Err(refuse(
                &name("status"),
                "必须是 pending、in_progress 或 completed",
            ))
        }
    };
    Ok(TodoItem {
        id: id.to_owned(),
        content: content.to_owned(),
        status,
    })
}
