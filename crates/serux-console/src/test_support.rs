//! Helpers the tests of this crate share: an audit log that keeps what it is given
//! and can be told to fail, and a way to get an `Approved` action the way the
//! application does.

use std::sync::Mutex;

use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_types::event::EventType;
use serux_types::permission::Mode;

use crate::{ActionEvent, ActionLog, AuditFailure};

/// Keeps events in order. `fail_at` makes the nth append (1-based) fail.
pub struct FakeLog {
    pub events: Mutex<Vec<ActionEvent>>,
    fail_at: Option<usize>,
}

impl FakeLog {
    pub fn new(fail_at: Option<usize>) -> Self {
        Self {
            events: Mutex::new(Vec::new()),
            fail_at,
        }
    }

    pub fn types(&self) -> Vec<EventType> {
        let events = self.events.lock().unwrap();
        events.iter().map(|e| e.event_type).collect()
    }
}

impl ActionLog for FakeLog {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        let mut events = self.events.lock().unwrap();
        if self.fail_at == Some(events.len() + 1) {
            return Err(AuditFailure);
        }
        events.push(event);
        Ok(())
    }
}

/// An approved action for `command`: a command that is not a plain read asks, and
/// is approved here as a person would, with the token only the card shows.
pub fn approved(id: &str, command: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: id.to_owned(),
        connection: "com:thor".to_owned(),
        command: command.to_owned(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([5; 16]))
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        other => panic!("{command}: unexpected {other:?}"),
    }
}
