//! The commands the model suggested, kept by the backend (T141, ADR-0042).
//!
//! The text of a suggestion lives here and nowhere else a click can reach: the
//! window sends an id, and the command that runs is the one stored under it. An
//! id works once. A click that is refused (a rule, a busy console, the person
//! saying no on the card) gives the id back; a click that was approved uses it
//! up. Everything is in memory and belongs to the open conversation.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[cfg(test)]
#[path = "suggestions_tests.rs"]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Fresh,
    /// A click is waiting for its card or running.
    Busy,
    Used,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub command: String,
    /// The id can still be clicked.
    pub open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimError {
    Unknown,
    /// Already run, or a click on it is in progress.
    Used,
}

struct Entry {
    command: String,
    state: State,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<String, Entry>,
    /// Ids of each assistant item, in the order of the commands in its text.
    by_item: HashMap<u64, Vec<String>>,
    /// The clicks that are waiting or running, so Stop can end them (RL-05).
    running: HashMap<String, tokio::task::AbortHandle>,
}

#[derive(Default)]
pub struct SuggestionBook {
    inner: Mutex<Inner>,
}

impl SuggestionBook {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The offers of an assistant item. Asked again for the same item it gives
    /// the same ids; `fresh_id` is only called for a command not seen yet.
    pub fn offer(
        &self,
        item_id: u64,
        commands: &[String],
        fresh_id: &mut dyn FnMut() -> String,
    ) -> Vec<Offer> {
        let mut g = self.lock();
        if !g.by_item.contains_key(&item_id) {
            let mut ids = Vec::new();
            for command in commands {
                let id = fresh_id();
                g.entries.insert(
                    id.clone(),
                    Entry {
                        command: command.clone(),
                        state: State::Fresh,
                    },
                );
                ids.push(id);
            }
            g.by_item.insert(item_id, ids);
        }
        let ids = g.by_item.get(&item_id).cloned().unwrap_or_default();
        ids.iter()
            .filter_map(|id| {
                let e = g.entries.get(id)?;
                Some(Offer {
                    id: id.clone(),
                    command: e.command.clone(),
                    open: e.state == State::Fresh,
                })
            })
            .collect()
    }

    /// Take the id for one click and give back the stored command.
    pub fn claim(&self, id: &str) -> Result<String, ClaimError> {
        let mut g = self.lock();
        let entry = g.entries.get_mut(id).ok_or(ClaimError::Unknown)?;
        if entry.state != State::Fresh {
            return Err(ClaimError::Used);
        }
        entry.state = State::Busy;
        Ok(entry.command.clone())
    }

    /// The task of a click, for Stop.
    pub fn register(&self, id: &str, task: tokio::task::AbortHandle) {
        self.lock().running.insert(id.to_owned(), task);
    }

    /// Stop: end every click that is waiting or running and give its id back.
    /// Returns how many there were.
    pub fn abort_all(&self) -> usize {
        let mut g = self.lock();
        let running: Vec<_> = g.running.drain().collect();
        for (id, task) in &running {
            task.abort();
            if let Some(entry) = g.entries.get_mut(id) {
                entry.state = State::Fresh;
            }
        }
        running.len()
    }

    /// The click is over: `used` when the command was approved, else the id can
    /// be clicked again.
    pub fn settle(&self, id: &str, used: bool) {
        let mut g = self.lock();
        g.running.remove(id);
        if let Some(entry) = g.entries.get_mut(id) {
            // An id given back by Stop is not touched again by the late settle.
            if entry.state == State::Busy {
                entry.state = if used { State::Used } else { State::Fresh };
            }
        }
    }

    /// A new or resumed conversation: the old ids stop working.
    pub fn clear(&self) {
        let mut g = self.lock();
        for task in g.running.values() {
            task.abort();
        }
        g.running.clear();
        g.entries.clear();
        g.by_item.clear();
    }
}
