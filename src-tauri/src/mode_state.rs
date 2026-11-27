//! The permission mode the person chose for a device while the app runs (T141,
//! DESIGN.md 4.8.1, 2.7, 4.13.3).
//!
//! The mode of a device is its `default_mode` (T124) unless the person switched
//! it. The switch belongs to the open conversation, like the session rules: a
//! new or resumed conversation starts from the device defaults again, and it is
//! never written to disk. `auto` is never a default, and a connection of the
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

/// The switches of the running conversation, by device id.
#[derive(Default)]
pub struct ModeBook {
    chosen: Mutex<HashMap<String, Mode>>,
    /// Told after every change, so the window can read the mode again.
    notify: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

impl ModeBook {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Mode>> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The mode for the next action of `device`: the switch, else its default.
    pub fn current(&self, device: &str, default: Mode) -> Mode {
        self.lock().get(device).copied().unwrap_or(default)
    }

    pub fn set(&self, device: &str, mode: Mode) {
        self.lock().insert(device.to_owned(), mode);
        self.changed();
    }

    pub fn set_notifier(&self, notify: Arc<dyn Fn() + Send + Sync>) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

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

    /// A connection of `device` went away or came back: `auto` ends. Returns
    /// whether it was `auto`.
    pub fn connection_changed(&self, device: &str) -> bool {
        let was_auto = {
            let mut chosen = self.lock();
            let auto = chosen.get(device) == Some(&Mode::Auto);
            if auto {
                chosen.remove(device);
            }
            auto
        };
        if was_auto {
            self.changed();
        }
        was_auto
    }

    /// A new or resumed conversation: every device is at its default again.
    pub fn clear(&self) {
        let had_any = {
            let mut chosen = self.lock();
            let any = !chosen.is_empty();
            chosen.clear();
            any
        };
        if had_any {
            self.changed();
        }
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
