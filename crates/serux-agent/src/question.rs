//! The answer to an `ask_user` card and what the model is told about it
//! (DESIGN.md 4.9.16, AC-204, AC-206). Pure: no I/O, and nothing here decides a
//! permission. The questions come from the model and the answer from the
//! person; both are only text (RL-04).

use serde::Deserialize;

use crate::tools::{Question, QuestionKind};

/// Longest typed answer, in characters (DESIGN.md 3.6.3).
pub const ANSWER_TEXT_MAX: usize = 500;

/// Second line of the result when the card is stopped. `reduce` writes it for an
/// `ask_user` call that was still open (DESIGN.md 4.9.16).
pub const STOPPED_QUESTION_TEXT: &str = "状态：stopped\n用户停止了本轮，问题没有回答。";

/// How a card ended; the same four names the audit event uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestionState {
    Answered,
    Skipped,
    Stopped,
    Superseded,
}

impl QuestionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Skipped => "skipped",
            Self::Stopped => "stopped",
            Self::Superseded => "superseded",
        }
    }
}

/// What the person did with the card.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum QuestionReply {
    /// "Submit": one answer per question, in the order of the card.
    Submit { answers: Vec<Answer> },
    /// "Skip".
    Skip,
    /// "Ask again with B" after a model switch (DESIGN.md 3.6.3).
    Supersede,
}

/// The answer to one question: the options picked (by position in the card) or
/// the line typed. A question with neither is "not answered".
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Answer {
    #[serde(default)]
    pub choices: Vec<usize>,
    #[serde(default)]
    pub text: String,
}

/// What a reply comes to: the state, how many questions got an answer, and the
/// result text before redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub state: QuestionState,
    pub answered: usize,
    pub text: String,
}

/// What `audit_question` records: ids and counts only, never the questions or
/// the answers (DESIGN.md 4.13.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionRecord {
    pub conversation: String,
    /// The device of the last message, when the conversation has one.
    pub device: Option<String>,
    pub question_count: usize,
    pub state: QuestionState,
    pub answered_count: usize,
}

/// Turn a reply into the result the model gets, or `None` when the reply does
/// not fit the card (wrong number of answers, an option the card does not have,
/// text where a choice is wanted, too long). A card that gets `None` stays open.
pub fn settle(questions: &[Question], reply: &QuestionReply) -> Option<Settled> {
    match reply {
        QuestionReply::Skip => Some(fixed(
            QuestionState::Skipped,
            "用户跳过了这些问题，没有回答。请按现有信息继续，或说明还缺什么。",
        )),
        QuestionReply::Supersede => Some(fixed(
            QuestionState::Superseded,
            "用户换了模型，请重新提出问题。",
        )),
        QuestionReply::Submit { answers } => submitted(questions, answers),
    }
}

fn fixed(state: QuestionState, sentence: &str) -> Settled {
    Settled {
        state,
        answered: 0,
        text: format!("状态：{}\n{sentence}", state.as_str()),
    }
}

fn submitted(questions: &[Question], answers: &[Answer]) -> Option<Settled> {
    if answers.len() != questions.len() {
        return None;
    }
    let mut text = format!("状态：{}\n用户已回答。", QuestionState::Answered.as_str());
    let mut answered = 0;
    for (n, (question, answer)) in questions.iter().zip(answers).enumerate() {
        let line = line_of(question, answer)?;
        if line.is_some() {
            answered += 1;
        }
        text.push_str(&format!(
            "\n第 {} 题：{}",
            n + 1,
            line.as_deref().unwrap_or("未回答")
        ));
    }
    Some(Settled {
        state: QuestionState::Answered,
        answered,
        text,
    })
}

/// The answer of one question as one line: `Some(None)` is "not answered",
/// `None` is an answer the card cannot give.
fn line_of(question: &Question, answer: &Answer) -> Option<Option<String>> {
    match question.kind {
        QuestionKind::Text => {
            if !answer.choices.is_empty() {
                return None;
            }
            let said = answer.text.trim();
            if said.chars().count() > ANSWER_TEXT_MAX {
                return None;
            }
            // One line per question: a typed line break cannot start another one.
            let said = said.replace(['\r', '\n'], " ");
            Some((!said.is_empty()).then_some(said))
        }
        QuestionKind::Single | QuestionKind::Multi => {
            if !answer.text.trim().is_empty() {
                return None;
            }
            picked(question, &answer.choices)
        }
    }
}

/// The labels of the picked options, in the order of the options.
fn picked(question: &Question, choices: &[usize]) -> Option<Option<String>> {
    let mut sorted = choices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let one_only = question.kind == QuestionKind::Single && sorted.len() > 1;
    if sorted.len() != choices.len() || one_only {
        return None;
    }
    let labels: Option<Vec<&str>> = sorted
        .iter()
        .map(|i| question.options.get(*i).map(String::as_str))
        .collect();
    let labels = labels?;
    Some((!labels.is_empty()).then(|| labels.join("；")))
}

#[cfg(test)]
#[path = "question_tests.rs"]
mod tests;
