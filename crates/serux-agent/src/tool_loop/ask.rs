//! `ask_user` in the tool loop (DESIGN.md 4.9.16, AC-204, AC-206): the card goes
//! on the call, the turn waits for the person, and their answer goes back as the
//! result. Nothing here reaches a device, and nothing decides a permission: the
//! questions come from the model and the answers from the person, and both are
//! only text (RL-04).

use serux_llm::Redacted;

use super::{failed, Ctx, Outcome};
use crate::question::{QuestionState, Settled, STOPPED_QUESTION_TEXT};
use crate::state::TurnStep;
use crate::tools::AskUser;
use crate::web::ask::{WebAsk, WebAskKind};

/// Put the card on the call, wait, and hand back the fixed text of how it ended
/// with the answers, redacted (RL-08). The turn waits here and does not time
/// out; a stop ends the task, which ends the wait (RL-05). The event
/// `question.answered` was written before the answer got here, by
/// `Conversation::answer_question`.
pub(super) async fn ask_user(ctx: &Ctx<'_>, call_id: &str, call: AskUser) -> Outcome {
    // Opened before the card shows, so an answer cannot come too early.
    let waiting = ctx.shared.open_question(call_id, call.questions.clone());
    let ask = WebAsk {
        kind: WebAskKind::Questions,
        subject: String::new(),
        detail: None,
        questions: call.questions,
        images: Vec::new(),
    };
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAsking {
            call_id: call_id.to_owned(),
            ask,
        },
    );
    // A dropped card (the window went away, a stop) ends like a stop.
    let settled = waiting.await.unwrap_or_else(|_| Settled {
        state: QuestionState::Stopped,
        answered: 0,
        text: STOPPED_QUESTION_TEXT.to_owned(),
    });
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAnswered {
            call_id: call_id.to_owned(),
        },
    );
    outcome_of(ctx, &settled)
}

fn outcome_of(ctx: &Ctx<'_>, settled: &Settled) -> Outcome {
    match Redacted::through(ctx.port.redactor(), &settled.text) {
        Ok(content) => Outcome {
            content,
            is_error: settled.state == QuestionState::Stopped,
            summary: summary_of(settled).to_owned(),
        },
        Err(_) => failed(),
    }
}

/// The one line of the finished card.
fn summary_of(settled: &Settled) -> &'static str {
    match settled.state {
        QuestionState::Answered => "已回答",
        QuestionState::Skipped => "已跳过",
        QuestionState::Stopped => "已停止",
        QuestionState::Superseded => "已换模型",
    }
}
