//! The only way an action gets permission to be sent (RL-01, AC-161).
//!
//! `Approved<T>` has private fields and no constructor outside this module. The
//! two ways to get one are in `ApprovalBook`: `submit`, when the decision for the
//! action is `Allow`, and `redeem`, when a person has approved a pending action
//! with the one-time nonce that was shown to them alone. The code that sends bytes
//! takes an `Approved<AiAction>`, so it cannot be handed anything else.
//!
//! The book is pure: it reads no clock and no random source. The caller passes the
//! nonce, so a test can fix it and the policy crate stays free of I/O.

use std::collections::HashMap;

use serux_types::risk::Risk;

use crate::decide::{decide, decide_fixed, Context, Decision, DenyReason, Source, Verdict};

/// An action the model asked for: a command for a connection. The text is what the
/// model wrote; what is sent is only ever what `Approved` carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiAction {
    pub id: String,
    pub connection: String,
    pub command: String,
}

/// Who gave the permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approver {
    /// The decision allowed it alone: a read, or a rule or a mode that lets it run.
    Policy,
    /// A person approved it.
    Person,
    /// The person switched the mode to one that allows it, while its card was
    /// open (DESIGN.md 4.9.17 (b)). Never R2: that needs its own tick (RL-02).
    ModeSwitch,
}

/// Permission to send an action. It cannot be built, cloned or taken apart by
/// anything but `ApprovalBook`: holding one is the proof that the decision and the
/// approval happened.
///
/// ```compile_fail
/// // The fields are private: it cannot be built by hand.
/// use serux_policy::{AiAction, Approved};
/// let action = AiAction { id: "a".into(), connection: "c".into(), command: "reboot".into() };
/// let _ = Approved { action, risk: serux_types::risk::Risk::R0 };
/// ```
///
/// ```compile_fail
/// // There is no constructor.
/// use serux_policy::{AiAction, Approved};
/// let action = AiAction { id: "a".into(), connection: "c".into(), command: "reboot".into() };
/// let _ = Approved::new(action);
/// ```
///
/// ```compile_fail
/// // It cannot be copied: one approval is one send.
/// fn needs_clone<T: Clone>() {}
/// needs_clone::<serux_policy::Approved<serux_policy::AiAction>>();
/// ```
#[derive(Debug)]
pub struct Approved<T> {
    action: T,
    risk: Risk,
    by: Approver,
    edited: bool,
    source: Source,
}

impl<T> Approved<T> {
    fn new(action: T, risk: Risk, by: Approver, edited: bool, source: Source) -> Self {
        Self {
            action,
            risk,
            by,
            edited,
            source,
        }
    }

    /// Where the action came from: the model, or a click on its suggestion.
    pub fn source(&self) -> Source {
        self.source
    }

    pub fn action(&self) -> &T {
        &self.action
    }

    pub fn into_action(self) -> T {
        self.action
    }

    pub fn risk(&self) -> Risk {
        self.risk
    }

    pub fn approver(&self) -> Approver {
        self.by
    }

    /// The person changed the command before approving it.
    pub fn was_edited(&self) -> bool {
        self.edited
    }
}

/// A one-time approval token. It is made from bytes the caller drew at random and is
/// only ever given to the window; the model never sees it (DESIGN.md 4.8.5).
#[derive(Clone, PartialEq, Eq)]
pub struct Nonce(String);

impl Nonce {
    /// 16 random bytes, written as hex.
    pub fn from_random(bytes: [u8; 16]) -> Self {
        Self(bytes.iter().map(|b| format!("{b:02x}")).collect())
    }

    /// The text the window sends back.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn matches(&self, given: &str) -> bool {
        // Same length is not a secret; compare every byte so a near miss takes as long as a far one.
        self.0.len() == given.len()
            && self
                .0
                .bytes()
                .zip(given.bytes())
                .fold(0u8, |diff, (a, b)| diff | (a ^ b))
                == 0
    }
}

impl std::fmt::Debug for Nonce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Nonce(..)")
    }
}

/// What the window needs to show the card: the action, why it asks, and the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCard {
    pub action: AiAction,
    pub risk: Risk,
    /// The card has the acknowledgement, and approving needs it ticked (R2).
    pub strong: bool,
    pub nonce: Nonce,
}

/// What `submit` came to.
#[derive(Debug)]
pub enum Outcome {
    /// It may be sent now.
    Approved(Approved<AiAction>),
    /// A person has to approve it; show the card.
    Pending(PendingCard),
    Denied(DenyReason),
}

/// Why an approval was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalError {
    /// There is no pending action with that id: never proposed, already approved, cancelled.
    UnknownAction,
    /// The token is not the one for this action.
    BadNonce,
    /// An R2 action needs the acknowledgement ticked.
    NeedsAcknowledgement,
    /// The decision now refuses the action (the mode changed, a rule was added).
    Denied(DenyReason),
    /// The edited command is riskier than the one that was shown: the person has to
    /// see it again. The card is the new one, with a new token.
    Reconfirm(PendingCard),
    /// The token is already the one of another pending action.
    NonceInUse,
    /// The action is keys, not a command line: there is no text to edit.
    NotEditable,
    /// A mode switch lets go only what the mode now allows by itself: this one
    /// still needs the person (R2, or no allowing rule or mode).
    NotReleasable,
}

struct Pending {
    action: AiAction,
    /// Where the action came from. Approving it later is decided as that source: an
    /// action the model sent does not become a click by waiting.
    source: Source,
    risk: Risk,
    strong: bool,
    nonce: Nonce,
    /// The level was given, not read from the text (keys). It is decided again
    /// at this level when the person approves, and the text cannot be edited.
    fixed: Option<Risk>,
}

/// The pending actions and the tokens that approve them.
#[derive(Default)]
pub struct ApprovalBook {
    pending: HashMap<String, Pending>,
}

impl ApprovalBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Decide `action` and either approve it, hold it for a person, or refuse it.
    /// `nonce` is used only when it is held.
    pub fn submit(
        &mut self,
        action: AiAction,
        source: Source,
        ctx: &Context<'_>,
        nonce: Nonce,
    ) -> Result<(Decision, Outcome), ApprovalError> {
        let decision = decide(&action.command, source, ctx);
        self.outcome_of(decision, action, source, None, nonce)
    }

    /// As `submit`, for an action whose level is known without reading text
    /// (keys, DESIGN.md 4.8.2). `action.command` is only what the card and the
    /// audit show; no rule is matched against it.
    pub fn submit_fixed(
        &mut self,
        action: AiAction,
        risk: Risk,
        source: Source,
        ctx: &Context<'_>,
        nonce: Nonce,
    ) -> Result<(Decision, Outcome), ApprovalError> {
        let decision = decide_fixed(risk, source, ctx);
        self.outcome_of(decision, action, source, Some(risk), nonce)
    }

    fn outcome_of(
        &mut self,
        decision: Decision,
        action: AiAction,
        source: Source,
        fixed: Option<Risk>,
        nonce: Nonce,
    ) -> Result<(Decision, Outcome), ApprovalError> {
        let held = |book: &mut Self, action, strong, nonce| {
            book.hold(action, (source, decision.risk, fixed), strong, nonce)
        };
        let outcome = match decision.verdict.clone() {
            // The click on a suggestion is the person's own approval of R0 and R1.
            Verdict::Allow => Outcome::Approved(Approved::new(
                action,
                decision.risk,
                if source == Source::UserClickedSuggestion {
                    Approver::Person
                } else {
                    Approver::Policy
                },
                false,
                source,
            )),
            Verdict::Deny(why) => Outcome::Denied(why),
            Verdict::Ask => Outcome::Pending(held(self, action, false, nonce)?),
            Verdict::AskStrong => Outcome::Pending(held(self, action, true, nonce)?),
        };
        Ok((decision, outcome))
    }

    fn hold(
        &mut self,
        action: AiAction,
        (source, risk, fixed): (Source, Risk, Option<Risk>),
        strong: bool,
        nonce: Nonce,
    ) -> Result<PendingCard, ApprovalError> {
        if self.pending.values().any(|p| p.nonce == nonce) {
            return Err(ApprovalError::NonceInUse);
        }
        let card = PendingCard {
            action: action.clone(),
            risk,
            strong,
            nonce: nonce.clone(),
        };
        // An action id proposed again replaces the earlier one: the old token stops working.
        self.pending.insert(
            action.id.clone(),
            Pending {
                action,
                source,
                risk,
                strong,
                nonce,
                fixed,
            },
        );
        Ok(card)
    }

    /// A person approves a pending action with its token. The decision is made again
    /// first: a mode switched to `observe` or a deny rule added since the card was
    /// shown still refuses it. The token is used up on success; a wrong token or a
    /// missing acknowledgement leaves the action pending for the right one.
    pub fn redeem(
        &mut self,
        action_id: &str,
        nonce: &str,
        acknowledged: bool,
        ctx: &Context<'_>,
    ) -> Result<Approved<AiAction>, ApprovalError> {
        self.check(action_id, nonce, acknowledged)?;
        let (command, source, fixed) = match self.pending.get(action_id) {
            Some(p) => (p.action.command.clone(), p.source, p.fixed),
            None => return Err(ApprovalError::UnknownAction),
        };
        // Decided again, and judged before the token is used up: a refusal ends the
        // pending action, a missing acknowledgement leaves it for the right answer.
        let now = match fixed {
            Some(risk) => decide_fixed(risk, source, ctx),
            None => decide(&command, source, ctx),
        };
        match now.verdict {
            Verdict::Deny(why) => {
                self.pending.remove(action_id);
                return Err(ApprovalError::Denied(why));
            }
            Verdict::AskStrong if !acknowledged => return Err(ApprovalError::NeedsAcknowledgement),
            _ => {}
        }
        let pending = self.take(action_id)?;
        Ok(Approved::new(
            pending.action,
            now.risk,
            Approver::Person,
            false,
            source,
        ))
    }

    /// The mode was switched while the card of `action_id` was open (T180). The
    /// decision is made again in `ctx`, the mode now in force: only an `Allow`
    /// goes, as `Approver::ModeSwitch`. A refusal ends the pending action; a
    /// verdict that still asks leaves it pending (`NotReleasable`), so no switch
    /// can stand in for the tick of an R2 (RL-02).
    pub fn redeem_released(
        &mut self,
        action_id: &str,
        nonce: &str,
        ctx: &Context<'_>,
    ) -> Result<Approved<AiAction>, ApprovalError> {
        self.check(action_id, nonce, false).or_else(|e| match e {
            // A strong card has no tick here; it is judged below, not by the check.
            ApprovalError::NeedsAcknowledgement => Ok(()),
            other => Err(other),
        })?;
        let (command, source, fixed) = match self.pending.get(action_id) {
            Some(p) => (p.action.command.clone(), p.source, p.fixed),
            None => return Err(ApprovalError::UnknownAction),
        };
        let now = match fixed {
            Some(risk) => decide_fixed(risk, source, ctx),
            None => decide(&command, source, ctx),
        };
        match now.verdict {
            Verdict::Deny(why) => {
                self.pending.remove(action_id);
                return Err(ApprovalError::Denied(why));
            }
            Verdict::Allow => {}
            Verdict::Ask | Verdict::AskStrong => return Err(ApprovalError::NotReleasable),
        }
        let pending = self.take(action_id)?;
        Ok(Approved::new(
            pending.action,
            now.risk,
            Approver::ModeSwitch,
            false,
            source,
        ))
    }

    /// As `redeem`, with the command changed by the person. The new text is decided
    /// again: refused stays refused, and if it is riskier than what was shown (an
    /// R2 where the card said R1), nothing is approved; the pending action takes the
    /// new text and `fresh`, and the new card is returned for the person to confirm.
    pub fn redeem_edited(
        &mut self,
        action_id: &str,
        nonce: &str,
        edited_command: &str,
        acknowledged: bool,
        ctx: &Context<'_>,
        fresh: Nonce,
    ) -> Result<Approved<AiAction>, ApprovalError> {
        let shown = self
            .pending
            .get(action_id)
            .ok_or(ApprovalError::UnknownAction)?;
        if !shown.nonce.matches(nonce) {
            return Err(ApprovalError::BadNonce);
        }
        if shown.fixed.is_some() {
            return Err(ApprovalError::NotEditable);
        }
        let (shown_risk, was_strong, source) = (shown.risk, shown.strong, shown.source);
        let now = decide(edited_command, source, ctx);
        if let Verdict::Deny(why) = now.verdict {
            self.pending.remove(action_id);
            return Err(ApprovalError::Denied(why));
        }
        let strong = now.verdict == Verdict::AskStrong;
        if now.risk > shown_risk && strong && !was_strong {
            return Err(ApprovalError::Reconfirm(self.rewrite(
                action_id,
                edited_command,
                now.risk,
                fresh,
            )?));
        }
        if strong && !acknowledged {
            return Err(ApprovalError::NeedsAcknowledgement);
        }
        let mut pending = self.take(action_id)?;
        pending.action.command = edited_command.to_owned();
        Ok(Approved::new(
            pending.action,
            now.risk,
            Approver::Person,
            true,
            source,
        ))
    }

    fn rewrite(
        &mut self,
        action_id: &str,
        command: &str,
        risk: Risk,
        fresh: Nonce,
    ) -> Result<PendingCard, ApprovalError> {
        if self.pending.values().any(|p| p.nonce == fresh) {
            return Err(ApprovalError::NonceInUse);
        }
        let pending = self
            .pending
            .get_mut(action_id)
            .ok_or(ApprovalError::UnknownAction)?;
        pending.action.command = command.to_owned();
        pending.risk = risk;
        pending.strong = true;
        pending.nonce = fresh.clone();
        Ok(PendingCard {
            action: pending.action.clone(),
            risk,
            strong: true,
            nonce: fresh,
        })
    }

    fn check(&self, action_id: &str, nonce: &str, acknowledged: bool) -> Result<(), ApprovalError> {
        let pending = self
            .pending
            .get(action_id)
            .ok_or(ApprovalError::UnknownAction)?;
        if !pending.nonce.matches(nonce) {
            return Err(ApprovalError::BadNonce);
        }
        if pending.strong && !acknowledged {
            return Err(ApprovalError::NeedsAcknowledgement);
        }
        Ok(())
    }

    fn take(&mut self, action_id: &str) -> Result<Pending, ApprovalError> {
        self.pending
            .remove(action_id)
            .ok_or(ApprovalError::UnknownAction)
    }

    /// The person refused it, or it was stopped: its token stops working.
    pub fn cancel(&mut self, action_id: &str) -> bool {
        self.pending.remove(action_id).is_some()
    }

    /// Stop: every pending action is cancelled, and their ids are returned (RL-05).
    pub fn cancel_all(&mut self) -> Vec<String> {
        let mut ids: Vec<String> = self.pending.drain().map(|(id, _)| id).collect();
        ids.sort();
        ids
    }

    pub fn is_pending(&self, action_id: &str) -> bool {
        self.pending.contains_key(action_id)
    }
}
