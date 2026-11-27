//! The window side of the approval card (T139, DESIGN.md 3.2, 4.8.5, AC-167).
//!
//! `ApprovalDesk` is the `Approvals` the app uses: it sends the card to the
//! window as an event and waits, with no timeout, for `ai_answer_approval`. The
//! wait ends by an answer or by the future being dropped (stop, RL-05); a
//! dropped card is closed in the window and never counts as an approval. The
//! nonce goes to the window alone (it is not part of anything the model sees).

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serux_agent::web::BoxFuture;
use tokio::sync::oneshot;

use crate::ai_approve::{Answer, Approvals, Card, Remember};

pub const APPROVAL_EVENT: &str = "ai-approval";

/// What the window shows for one card. The nonce goes to the window alone.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenCard {
    pub action_id: String,
    pub nonce: String,
    pub call_id: String,
    pub connection: String,
    pub channel: String,
    pub dirty: bool,
    pub can_remember: bool,
    pub risk: String,
    pub strong: bool,
    pub command: String,
    pub purpose: String,
    pub expected_effect: String,
    pub rollback: Option<String>,
}

/// What the window is told, camelCase as in `ui/src/ai/api.ts`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ApprovalEvent {
    /// A card to show. A card with the same `action_id` replaces the old one
    /// (an edit that raised the risk).
    Open(Box<OpenCard>),
    /// The card is gone without an answer from the window (stop, cancel).
    #[serde(rename_all = "camelCase")]
    Closed { action_id: String },
}

/// What the window sends back, as `ai_answer_approval` receives it.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AnswerIn {
    #[serde(rename_all = "camelCase")]
    Approve {
        nonce: String,
        acknowledged: bool,
        edited: Option<String>,
        #[serde(default)]
        remember: Option<Remember>,
    },
    Reject {
        reason: String,
    },
}

/// Why an answer was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerError {
    /// No card is waiting for this action (answered already, or stopped).
    Unknown,
}

pub type Emit = Arc<dyn Fn(ApprovalEvent) + Send + Sync>;

type Waiting = HashMap<String, oneshot::Sender<Answer>>;

pub struct ApprovalDesk {
    emit: Emit,
    waiting: Arc<Mutex<Waiting>>,
}

fn lock(m: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ApprovalDesk {
    pub fn new(emit: Emit) -> Self {
        Self {
            emit,
            waiting: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Hand the person's answer to the wait of `action_id`. An answer takes the
    /// wait out: a second one is `Unknown`.
    pub fn answer(&self, action_id: &str, answer: AnswerIn) -> Result<(), AnswerError> {
        let tx = lock(&self.waiting)
            .remove(action_id)
            .ok_or(AnswerError::Unknown)?;
        let answer = match answer {
            AnswerIn::Approve {
                nonce,
                acknowledged,
                edited,
                remember,
            } => Answer::Approve {
                nonce,
                acknowledged,
                edited,
                remember,
            },
            AnswerIn::Reject { reason } => Answer::Reject { reason },
        };
        tx.send(answer).map_err(|_| AnswerError::Unknown)
    }
}

/// Takes the card off the desk and out of the window however the wait ends.
struct Shown {
    id: String,
    waiting: Arc<Mutex<Waiting>>,
    emit: Emit,
    answered: bool,
}

impl Drop for Shown {
    fn drop(&mut self) {
        lock(&self.waiting).remove(&self.id);
        if !self.answered {
            (self.emit)(ApprovalEvent::Closed {
                action_id: self.id.clone(),
            });
        }
    }
}

impl Approvals for ApprovalDesk {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        let id = card.action.id.clone();
        let (tx, rx) = oneshot::channel();
        // Registered before the window hears of the card, so an answer cannot
        // come too early.
        lock(&self.waiting).insert(id.clone(), tx);
        (self.emit)(ApprovalEvent::Open(Box::new(OpenCard {
            action_id: id.clone(),
            nonce: card.nonce.clone(),
            call_id: card.call_id.clone(),
            connection: card.action.connection.clone(),
            channel: card.channel.clone(),
            dirty: card.dirty,
            can_remember: card.can_remember,
            risk: card.risk.label().to_owned(),
            strong: card.strong,
            command: card.action.command.clone(),
            purpose: card.purpose.clone(),
            expected_effect: card.expected_effect.clone(),
            rollback: card.rollback.clone(),
        })));
        let shown = Shown {
            id,
            waiting: Arc::clone(&self.waiting),
            emit: Arc::clone(&self.emit),
            answered: false,
        };
        Box::pin(async move {
            // Moved in whole: the guard must live as long as the wait, not as
            // long as this call.
            let mut shown = shown;
            let answer = rx.await;
            shown.answered = answer.is_ok();
            // A wait that ends without an answer is a refusal, never an approval.
            answer.unwrap_or(Answer::Reject {
                reason: "审批卡片已关闭".to_owned(),
            })
        })
    }
}

#[cfg(test)]
#[path = "ai_approval_tests.rs"]
mod tests;
