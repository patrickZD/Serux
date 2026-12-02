//! `ask_user` input (DESIGN.md 4.9.16). Checked by hand like every tool: a field
//! the schema does not name is refused, and the reason names the field, never
//! the value. The questions come from the model, so they are untrusted text:
//! the card shows them as plain text and nothing decides on them (RL-04, RL-15).

use serde_json::{Map, Value};

use super::args::{only, refuse, without_blank};
use super::ArgError;

/// Most questions in one call.
pub const MAX_QUESTIONS: usize = 4;
/// Longest question, in characters.
pub const QUESTION_MAX: usize = 200;
/// Most options of one question.
pub const MAX_OPTIONS: usize = 6;
/// Longest option, in characters.
pub const OPTION_MAX: usize = 100;

/// How a question is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    /// One of the options.
    Single,
    /// Any number of the options.
    Multi,
    /// One line the person types.
    Text,
}

/// One question of a card.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Question {
    pub question: String,
    pub kind: QuestionKind,
    /// Empty for `Text`; 1 to `MAX_OPTIONS` otherwise.
    pub options: Vec<String>,
}

/// A checked `ask_user` call: 1 to `MAX_QUESTIONS` questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskUser {
    pub questions: Vec<Question>,
}

pub fn parse_ask_user(input: &Value) -> Result<AskUser, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    only(fields, &["questions"])?;
    let list = fields
        .get("questions")
        .and_then(Value::as_array)
        .filter(|l| (1..=MAX_QUESTIONS).contains(&l.len()))
        .ok_or_else(|| refuse("questions", "必填，1 到 4 个问题"))?;
    let questions = list
        .iter()
        .enumerate()
        .map(|(i, q)| parse_question(i + 1, q))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AskUser { questions })
}

fn parse_question(n: usize, value: &Value) -> Result<Question, ArgError> {
    let name = |field: &str| format!("questions[{n}].{field}");
    let object = value
        .as_object()
        .ok_or_else(|| refuse(&format!("questions[{n}]"), "必须是对象"))?;
    // A model that fills every field of the schema sends `options: []` on a text question.
    let fields = without_blank(object, &["options"]);
    only(&fields, &["question", "kind", "options"])?;
    let text = fields
        .get("question")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty() && t.chars().count() <= QUESTION_MAX)
        .ok_or_else(|| refuse(&name("question"), "必填，1 到 200 个字符"))?;
    let kind = match fields.get("kind").and_then(Value::as_str) {
        Some("single") => QuestionKind::Single,
        Some("multi") => QuestionKind::Multi,
        Some("text") => QuestionKind::Text,
        _ => return Err(refuse(&name("kind"), "必须是 single、multi 或 text")),
    };
    let options = parse_options(&fields, kind).map_err(|why| refuse(&name("options"), why))?;
    Ok(Question {
        question: text.to_owned(),
        kind,
        options,
    })
}

/// The options of a question: none for a text question, 1 to `MAX_OPTIONS`
/// distinct ones for the others.
fn parse_options(
    fields: &Map<String, Value>,
    kind: QuestionKind,
) -> Result<Vec<String>, &'static str> {
    let given = fields.get("options");
    if kind == QuestionKind::Text {
        return match given {
            None => Ok(Vec::new()),
            Some(_) => Err("文字题不能带选项"),
        };
    }
    let list = given
        .and_then(Value::as_array)
        .filter(|l| (1..=MAX_OPTIONS).contains(&l.len()))
        .ok_or("单选和多选必填，1 到 6 个选项")?;
    let mut out: Vec<String> = Vec::with_capacity(list.len());
    for item in list {
        let option = item
            .as_str()
            .filter(|o| !o.trim().is_empty() && o.chars().count() <= OPTION_MAX)
            .ok_or("每个选项是 1 到 100 个字符的文字")?;
        if out.iter().any(|o| o == option) {
            return Err("同一题里的选项不能重复");
        }
        out.push(option.to_owned());
    }
    Ok(out)
}
