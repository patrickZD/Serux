//! The permission mode the person chose for a device while the app runs (T141,
//! DESIGN.md 4.8.1, 2.7, 4.13.3).
//!
//! The mode of a device is its `default_mode` (T124) unless the person switched
//! it. The switch belongs to the open conversations of the device: a new or
//! resumed conversation starts from the device default again unless another
//! tab of the device is open, the last tab of the device closing clears it
//! (ADR-0062 B15), and it is never written to disk. `auto` is never a default, and a connection of the
//! device going away puts it back to `ask`. A switch writes `mode.changed`
//! first; when that cannot be written the mode stays as it was (RL-10).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::json;
use serux_types::event::{Actor, EventType};
use serux_types::permission::Mode;
use time::OffsetDateTime;

use crate::audit_queue::{AuditEntry, AuditQueue, AuditSink, QueueError};

#[cfg(test)]
#[path = "mode_state_tests.rs"]
mod tests;

/// The switches of the running conversations, by device id. One book is
/// shared by every tab (ADR-0062 B11): it also knows which open tab is bound
/// to which device, so a tab's new or resumed conversation, or its close,
/// clears a device's mode only when no other tab of that device is open (B15).
#[derive(Default)]
pub struct ModeBook {
    book: Mutex<Book>,
    /// Told after every change, so the window can read the mode again.
    notify: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

#[derive(Default)]
struct Book {
    chosen: HashMap<String, Mode>,
    /// The device of each open tab, by tab key (a connection id).
    bound: HashMap<String, String>,
}

impl Book {
    /// Another open tab than `key` is bound to `device`.
    fn held_by_another(&self, key: &str, device: &str) -> bool {
        self.bound.iter().any(|(k, d)| k != key && d == device)
    }
}

impl ModeBook {
    fn lock(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The mode for the next action of `device`: the switch, else its default.
    pub fn current(&self, device: &str, default: Mode) -> Mode {
        self.lock().chosen.get(device).copied().unwrap_or(default)
    }

    pub fn set(&self, device: &str, mode: Mode) {
        self.lock().chosen.insert(device.to_owned(), mode);
        self.changed();
    }

    pub fn set_notifier(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

    /// Called with no lock of the book held.
    fn changed(&self) {
        let notify = self
            .notify
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(notify) = notify {
            notify();
        }
    }

    /// Tell the window when `removed` is true; hands it back.
    fn told(&self, removed: bool) -> bool {
        if removed {
            self.changed();
        }
        removed
    }

    /// A connection of `device` went away or came back: `auto` ends. Returns
    /// whether it was `auto`.
    pub fn connection_changed(&self, device: &str) -> bool {
        let was_auto = {
            let mut book = self.lock();
            let auto = book.chosen.get(device) == Some(&Mode::Auto);
            if auto {
                book.chosen.remove(device);
            }
            auto
        };
        self.told(was_auto)
    }

    /// The tab `key` is open and bound to `device`.
    pub fn bind(&self, key: &str, device: &str) {
        self.lock().bound.insert(key.to_owned(), device.to_owned());
    }

    /// The tab `key` closed. When it was the last open tab of its device, the
    /// device is at its default again. Asked again it does nothing.
    pub fn unbind(&self, key: &str) {
        let removed = {
            let mut book = self.lock();
            match book.bound.remove(key) {
                Some(device) if !book.bound.values().any(|d| *d == device) => {
                    book.chosen.remove(&device).is_some()
                }
                _ => false,
            }
        };
        self.told(removed);
    }

    /// A new or resumed conversation in the tab `key` (`None` is the general
    /// conversation). A tab puts its own device back to the default unless
    /// another tab of the device is open; the general conversation does so for
    /// every device no tab is bound to.
    pub fn reset_for(&self, key: Option<&str>) {
        let removed = {
            let mut book = self.lock();
            let before = book.chosen.len();
            match key {
                Some(k) => {
                    let mine = book.bound.get(k).cloned();
                    if let Some(device) = mine.filter(|d| !book.held_by_another(k, d)) {
                        book.chosen.remove(&device);
                    }
                }
                None => {
                    let Book { chosen, bound } = &mut *book;
                    chosen.retain(|device, _| bound.values().any(|d| d == device));
                }
            }
            book.chosen.len() != before
        };
        self.told(removed);
    }
}

pub fn label(mode: Mode) -> &'static str {
    match mode {
        Mode::Observe => "observe",
        Mode::Ask => "ask",
        Mode::Auto => "auto",
    }
}

/// What a switch did, for the caller to tell the model and the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Switched {
    pub from: Mode,
    pub to: Mode,
}

/// Switch `device` to `to`: the audit event first, then the mode. `default` is
/// the device's `default_mode`. Choosing the mode already in force changes
/// nothing and writes nothing.
pub fn switch(
    book: &ModeBook,
    queue: &AuditQueue,
    sink: &dyn AuditSink,
    device: &str,
    default: Mode,
    to: Mode,
) -> Result<Option<Switched>, QueueError> {
    let from = book.current(device, default);
    if from == to {
        return Ok(None);
    }
    let entry = AuditEntry {
        ts: OffsetDateTime::now_utc(),
        event_type: EventType::ModeChanged,
        actor: Actor::User,
        payload: json!({
            "from": label(from),
            "to": label(to),
            "scope": "session",
            "device": device,
        }),
    };
    queue.record_change(sink, device, entry)?;
    book.set(device, to);
    Ok(Some(Switched { from, to }))
}
