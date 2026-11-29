//! Who may write to a connection (DESIGN.md 4.7.4, ADR-0011, AC-166, T133).
//!
//! One holder at a time: the person (the default), one AI action, or the system
//! (for the interrupt of a stop). While the AI or the system holds it, the person's
//! keys are not sent. The AI gets it only when nobody else holds it, the console
//! is at an idle prompt, and the person has stopped typing.
//!
//! A takeover needs nobody's answer: it changes the holder and sets a flag the
//! running action polls, so it works the same with the model unreachable (RL-05,
//! AC-08). The lease keeps no clock: callers pass the time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::state::{ConsoleState, NotIdle};

/// `<TAKEOVER_LATENCY_MS>`: how fast a takeover must end the running action.
pub const TAKEOVER_LATENCY_MS: u64 = 200;

/// `<USER_IDLE_MS>`: how long a person must have stopped typing before the AI may
/// write.
pub const USER_IDLE_MS: u64 = 1500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    User,
    AiAction(String),
    /// The system, for a reason such as `stop`.
    System(String),
}

/// Why the AI did not get the lease.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    Held(Holder),
    NotIdle(NotIdle),
    /// The person pressed a key too recently; try again after `retry_in_ms`.
    UserTyping {
        retry_in_ms: u64,
    },
}

/// Set when a person takes over. The action that was given it polls it.
pub type TakeoverFlag = Arc<AtomicBool>;

pub struct WriteLease {
    holder: Holder,
    last_key_ms: Option<u64>,
    flag: TakeoverFlag,
}

impl Default for WriteLease {
    fn default() -> Self {
        Self::new()
    }
}

impl WriteLease {
    pub fn new() -> Self {
        Self {
            holder: Holder::User,
            last_key_ms: None,
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn holder(&self) -> &Holder {
        &self.holder
    }

    /// A key of the person at `now_ms`. `Ok` means send it; `Err` carries who holds
    /// the lease, for the "input rejected" notice. A refused key still shows the
    /// person is active.
    pub fn user_key(&mut self, now_ms: u64) -> Result<(), Holder> {
        self.last_key_ms = Some(now_ms);
        match &self.holder {
            Holder::User => Ok(()),
            other => Err(other.clone()),
        }
    }

    /// The AI asks for the lease for `action_id`. Returns the flag that a takeover
    /// sets.
    pub fn acquire_ai(
        &mut self,
        action_id: &str,
        state: ConsoleState,
        now_ms: u64,
    ) -> Result<TakeoverFlag, Denied> {
        if self.holder != Holder::User {
            return Err(Denied::Held(self.holder.clone()));
        }
        state.check_run_command().map_err(Denied::NotIdle)?;
        self.take_for_ai(action_id, now_ms)
    }

    /// The AI asks for the lease to type keys. A command waits for a shell prompt;
    /// keys are for what is not at one (a pager, a boot log, a menu), so only the
    /// other two conditions hold: nobody else has it and the person has stopped
    /// typing. Whether the keys fit the state is the policy's to judge.
    pub fn acquire_ai_keys(
        &mut self,
        action_id: &str,
        now_ms: u64,
    ) -> Result<TakeoverFlag, Denied> {
        if self.holder != Holder::User {
            return Err(Denied::Held(self.holder.clone()));
        }
        self.take_for_ai(action_id, now_ms)
    }

    /// How long until the person counts as having stopped typing; 0 when they
    /// already have. The AI is refused the lease until then.
    pub fn typing_quiet_in_ms(&self, now_ms: u64) -> u64 {
        self.last_key_ms.map_or(0, |last| {
            USER_IDLE_MS.saturating_sub(now_ms.saturating_sub(last))
        })
    }

    /// The person must have stopped typing; then the AI holds it.
    fn take_for_ai(&mut self, action_id: &str, now_ms: u64) -> Result<TakeoverFlag, Denied> {
        if let Some(last) = self.last_key_ms {
            let quiet_since = now_ms.saturating_sub(last);
            if quiet_since < USER_IDLE_MS {
                return Err(Denied::UserTyping {
                    retry_in_ms: USER_IDLE_MS - quiet_since,
                });
            }
        }
        self.holder = Holder::AiAction(action_id.to_owned());
        self.flag = Arc::new(AtomicBool::new(false));
        Ok(self.flag.clone())
    }

    /// The action ended, timed out or was cancelled. Only the holder can let go.
    pub fn release_ai(&mut self, action_id: &str) -> bool {
        if matches!(&self.holder, Holder::AiAction(id) if id == action_id) {
            self.holder = Holder::User;
            return true;
        }
        false
    }

    /// The system takes the lease for `reason`. It never takes it from an action:
    /// the action ends first.
    pub fn hold_system(&mut self, reason: &str) -> Result<(), Holder> {
        if self.holder != Holder::User {
            return Err(self.holder.clone());
        }
        self.holder = Holder::System(reason.to_owned());
        Ok(())
    }

    pub fn release_system(&mut self, reason: &str) -> bool {
        if matches!(&self.holder, Holder::System(r) if r == reason) {
            self.holder = Holder::User;
            return true;
        }
        false
    }

    /// The person takes the lease back now. Returns who held it, or `None` when it
    /// was already theirs.
    pub fn takeover(&mut self) -> Option<Holder> {
        if self.holder == Holder::User {
            return None;
        }
        self.flag.store(true, Ordering::SeqCst);
        Some(std::mem::replace(&mut self.holder, Holder::User))
    }
}
