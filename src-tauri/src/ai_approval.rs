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
use serux_types::permission::Mode;
use tokio::sync::oneshot;

use crate::ai_approve::{Answer, Approvals, Card, Remember};

pub const APPROVAL_EVENT: &str = "ai-approval";

/// What the window shows for one card. The nonce goes to the window alone.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenCard {
    /// The tab the card belongs to (a connection id); `None` for the general
    /// conversation. The window shows the card in that tab only (ADR-0062 B7).
    pub key: Option<String>,
    /// The chat handle within the tab (T173, DESIGN.md §3.6.2). The window
    /// shows the card in that chat's page tab only.
    pub chat: Option<u32>,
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
    /// Set when the card acts on a device linked from another tab (ADR-0069).
    pub linked_device: Option<String>,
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
    Closed {
        action_id: String,
        key: Option<String>,
    },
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

/// A card on the desk: whose it is, what the window was shown, who waits.
struct Entry {
    key: Option<String>,
    card: OpenCard,
    tx: oneshot::Sender<Answer>,
}

type Waiting = HashMap<String, Entry>;

pub struct ApprovalDesk {
    emit: Emit,
    waiting: Arc<Mutex<Waiting>>,
}

/// Whether a switch to `mode` settles this card: `auto` lets go the cards that
/// need no tick, `observe` ends all of them.
fn settles(mode: Mode, card: &OpenCard) -> bool {
    match mode {
        Mode::Observe => true,
        Mode::Auto => !card.strong,
        Mode::Ask => false,
    }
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

    /// The cards still waiting in the tab `key`, so the window can rebuild its
    /// markers after a reload. Sorted by action id for a stable order.
    pub fn open_cards(&self, key: &Option<String>) -> Vec<OpenCard> {
        let mut cards: Vec<OpenCard> = lock(&self.waiting)
            .values()
            .filter(|e| &e.key == key)
            .map(|e| e.card.clone())
            .collect();
        cards.sort_by(|a, b| a.action_id.cmp(&b.action_id));
        cards
    }

    /// A mode switch settles the cards still open for the device `of` picks out
    /// (T180, DESIGN.md 4.9.17 (b), AC-218). `Auto` answers the cards that need no
    /// tick (R0, R1) with their own nonce, through the same wait an answer from the
    /// window ends; R2 stays. `Observe` rejects every one of them. `Ask` changes
    /// nothing. The decision is made again when the answer is redeemed, so this
    /// cannot lower a level. Returns how many cards were settled; the window is
    /// told each one is gone.
    pub fn settle_for_mode(&self, mode: Mode, of: impl Fn(&OpenCard) -> bool) -> usize {
        let settled: Vec<(String, Entry)> = {
            let mut waiting = lock(&self.waiting);
            let ids: Vec<String> = waiting
                .iter()
                .filter(|(_, e)| of(&e.card) && settles(mode, &e.card))
                .map(|(id, _)| id.clone())
                .collect();
            ids.into_iter()
                .filter_map(|id| waiting.remove(&id).map(|e| (id, e)))
                .collect()
        };
        let count = settled.len();
        for (id, entry) in settled {
            let answer = match mode {
                Mode::Observe => Answer::Reject {
                    reason: "mode_switch".to_owned(),
                },
                mode => Answer::Released {
                    nonce: entry.card.nonce.clone(),
                    mode,
                },
            };
            (self.emit)(ApprovalEvent::Closed {
                action_id: id,
                key: entry.key.clone(),
            });
            let _ = entry.tx.send(answer);
        }
        count
    }

    /// An answer in the general conversation (no key).
    pub fn answer(&self, action_id: &str, answer: AnswerIn) -> Result<(), AnswerError> {
        self.answer_for(action_id, &None, answer)
    }

    /// Hand the person's answer to the wait of `action_id`. An answer takes the
    /// wait out: a second one is `Unknown`. An answer whose `key` is not the
    /// card's tab is `Unknown` as well and leaves the card waiting.
    pub fn answer_for(
        &self,
        action_id: &str,
        key: &Option<String>,
        answer: AnswerIn,
    ) -> Result<(), AnswerError> {
        let entry = {
            let mut waiting = lock(&self.waiting);
            match waiting.get(action_id) {
                Some(entry) if &entry.key == key => waiting.remove(action_id),
                _ => None,
            }
        }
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
        entry.tx.send(answer).map_err(|_| AnswerError::Unknown)
    }
}

/// The approver of one tab: stamps the tab's key and chat handle on every
/// card it opens, so the window shows the card in that tab's chat only.
pub struct ScopedApprovals {
    inner: Arc<dyn Approvals>,
    key: String,
    chat: u32,
}

impl ScopedApprovals {
    pub fn new(inner: Arc<dyn Approvals>, key: String, chat: u32) -> Self {
        Self { inner, key, chat }
    }
}

impl Approvals for ScopedApprovals {
    fn ask<'a>(&'a self, card: Card, cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        self.inner
            .ask_for_chat(Some(self.key.clone()), Some(self.chat), card, cancel)
    }
}

/// Takes the card off the desk and out of the window however the wait ends.
struct Shown {
    id: String,
    key: Option<String>,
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
                key: self.key.clone(),
            });
        }
    }
}

fn open_card(card: &Card, key: &Option<String>, chat: Option<u32>) -> OpenCard {
    OpenCard {
        key: key.clone(),
        chat,
        action_id: card.action.id.clone(),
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
        linked_device: card.linked_device.clone(),
    }
}

impl Approvals for ApprovalDesk {
    fn ask<'a>(&'a self, card: Card, cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        self.ask_for_chat(None, None, card, cancel)
    }

    fn ask_for<'a>(
        &'a self,
        key: Option<String>,
        card: Card,
        cancel: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Answer> {
        self.ask_for_chat(key, None, card, cancel)
    }

    fn ask_for_chat<'a>(
        &'a self,
        key: Option<String>,
        chat: Option<u32>,
        card: Card,
        _cancel: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Answer> {
        let id = card.action.id.clone();
        let (tx, rx) = oneshot::channel();
        let open = open_card(&card, &key, chat);
        lock(&self.waiting).insert(
            id.clone(),
            Entry {
                key: key.clone(),
                card: open.clone(),
                tx,
            },
        );
        (self.emit)(ApprovalEvent::Open(Box::new(open)));
        let shown = Shown {
            id,
            key,
            waiting: Arc::clone(&self.waiting),
            emit: Arc::clone(&self.emit),
            answered: false,
        };
        Box::pin(async move {
            let mut shown = shown;
            let answer = rx.await;
            shown.answered = answer.is_ok();
            answer.unwrap_or(Answer::Reject {
                reason: "审批卡片已关闭".to_owned(),
            })
        })
    }
}

#[cfg(test)]
#[path = "ai_approval_tests.rs"]
mod tests;
