//! Decision and approval of one AI command (T137, DESIGN.md 4.8.4, 4.8.5,
//! 4.13.3, AC-161, AC-162).
//!
//! The order is the contract: `action.proposed` and `action.decided` are written
//! first (a failed write refuses the action and nobody is asked), then the
//! decision stands: refused, allowed, or put to the person on a card. What comes
//! out is an `Approved<AiAction>` and nothing else (RL-01). No answer of the
//! person lowers a decision (RL-02): the book decides again when it redeems.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Value};
use serux_agent::actions::Rejection;
use serux_agent::tools::RunCommand;
use serux_agent::web::BoxFuture;
use serux_console::{ActionEvent, ActionLog};
use serux_llm::Redactor;
use serux_policy::{
    decide, decide_fixed, AiAction, ApprovalBook, ApprovalError, Approved, ConsoleAccepts, Context,
    Decision, DenyReason, Nonce, Outcome, PendingCard, ProfileRule, Rule, RuleHit, Source, Verdict,
};
use serux_types::event::{Actor, EventType};
use serux_types::permission::Mode;
use serux_types::risk::Risk;

#[cfg(test)]
#[path = "ai_approve_tests.rs"]
mod tests;

/// What the decision reads about the connection and the person's settings.
pub struct Gate<'a> {
    pub mode: Mode,
    /// A name of DESIGN.md 4.6.3; `None` for an SSH exec channel, which has no
    /// state machine.
    pub console_state: Option<&'a str>,
    pub accepts: ConsoleAccepts,
    pub console_kind: &'a str,
    pub rules: &'a [Rule],
    pub profile: &'a [ProfileRule],
    /// The inline chat runs read-only commands only (DESIGN.md 4.9.17 (c)): after the
    /// decision, anything above R0 is refused with no card. The mode and the rules
    /// still decide first, so `observe` and a deny rule keep their own reasons.
    pub r0_only: bool,
}

impl Gate<'_> {
    fn context(&self) -> Context<'_> {
        Context {
            mode: self.mode,
            console: self.accepts,
            console_kind: self.console_kind,
            rules: self.rules,
            profile: self.profile,
        }
    }
}

/// What the person is shown. The nonce goes to the window alone and comes back
/// with the answer; it is never part of anything the model sees (DESIGN.md 4.8.5).
#[derive(Debug, Clone)]
pub struct Card {
    pub action: AiAction,
    pub risk: Risk,
    /// Needs the acknowledgement ticked (R2).
    pub strong: bool,
    pub nonce: String,
    /// The model's id of the call the card belongs to, so the step row of that
    /// call can say it waits for the person. Not a secret and not the nonce.
    pub call_id: String,
    /// `exec`, `terminal` or `serial`.
    pub channel: String,
    /// The terminal holds input the person typed and has not sent.
    pub dirty: bool,
    /// The card may offer "don't ask again": a command that is not R2.
    pub can_remember: bool,
    pub purpose: String,
    pub expected_effect: String,
    pub rollback: Option<String>,
    /// The name of the device the card acts on, set only when the connection was
    /// linked from another tab (ADR-0069): the card then marks it as cross-device.
    pub linked_device: Option<String>,
}

/// How far a "don't ask again" reaches (DESIGN.md 3.2, 4.8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Remember {
    Session,
    Device,
}

/// What the person answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Approve {
        nonce: String,
        acknowledged: bool,
        /// The command as the person changed it.
        edited: Option<String>,
        /// Ask no more about this kind of command. Taken only when the card
        /// was not R2 (RL-02): a strong card has no such choice.
        remember: Option<Remember>,
    },
    /// The person switched the mode while the card was open (T180): the card is
    /// let go if `mode`, the mode now in force, allows the command by itself.
    Released {
        nonce: String,
        mode: Mode,
    },
    Reject {
        reason: String,
    },
}

/// Where a card is shown and its answer comes from. The future ends when the
/// person answers or when it is dropped (stop, RL-05).
pub trait Approvals: Send + Sync {
    fn ask<'a>(&'a self, card: Card, cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer>;

    /// As `ask`, for the card of the tab `key` (`None` is the general
    /// conversation). An approver that does not tell tabs apart ignores it.
    fn ask_for<'a>(
        &'a self,
        _key: Option<String>,
        card: Card,
        cancel: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Answer> {
        self.ask(card, cancel)
    }

    /// As `ask_for`, with an optional chat handle within the tab (T173,
    /// DESIGN.md §3.6.2). The default ignores the chat.
    fn ask_for_chat<'a>(
        &'a self,
        key: Option<String>,
        _chat: Option<u32>,
        card: Card,
        cancel: Arc<AtomicBool>,
    ) -> BoxFuture<'a, Answer> {
        self.ask_for(key, card, cancel)
    }
}

/// The approver until the card exists (T139): every command that needs the
/// person is refused, so nothing is approved without them (RL-02).
pub struct RefuseAll;

impl Approvals for RefuseAll {
    fn ask<'a>(&'a self, _card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        Box::pin(async {
            Answer::Reject {
                reason: "审批界面还不可用，这条命令需要用户确认，请用户在终端里手动执行".to_owned(),
            }
        })
    }
}

/// What the model asked to send, in the words the audit and the card use. It is
/// built from a command or from keys; the approval does not care which.
pub struct Proposal<'a> {
    /// `run_command` or `send_keys` (DESIGN.md 4.13.3).
    pub kind: &'a str,
    /// The model's id of the call.
    pub call_id: &'a str,
    pub connection: &'a str,
    /// `exec`, `terminal` or `serial`.
    pub channel: &'a str,
    /// The command line, or the keys as written. What the card shows.
    pub text: &'a str,
    pub purpose: &'a str,
    pub expected_effect: &'a str,
    pub rollback: Option<&'a str>,
    /// The level the policy gave it without reading text (keys). `None` for a
    /// command, which is classified and matched against the rules.
    pub fixed: Option<Risk>,
    /// The id of the suggestion the person clicked (ADR-0042). `None` for what
    /// the model asked for itself.
    pub suggestion: Option<&'a str>,
    /// The model id of the endpoint; shown in the timeline source label.
    pub model: &'a str,
    /// See `Card::linked_device`.
    pub linked_device: Option<&'a str>,
}

impl<'a> Proposal<'a> {
    fn source(&self) -> Source {
        if self.suggestion.is_some() {
            Source::UserClickedSuggestion
        } else {
            Source::Ai
        }
    }

    /// The command of a clicked suggestion: no purpose and no rollback, the
    /// person reads the whole command on the card.
    pub fn suggestion(call: &'a RunCommand, id: &'a str) -> Self {
        Self {
            suggestion: Some(id),
            ..Self::command(call, id)
        }
    }

    pub fn command(call: &'a RunCommand, call_id: &'a str) -> Self {
        let channel = match call.channel {
            serux_agent::tools::RunChannel::Exec => "exec",
            serux_agent::tools::RunChannel::Terminal => "terminal",
        };
        Self {
            kind: "run_command",
            call_id,
            connection: &call.connection,
            channel,
            text: &call.command,
            purpose: &call.purpose,
            expected_effect: &call.expected_effect,
            rollback: call.rollback.as_deref(),
            fixed: None,
            suggestion: None,
            model: "",
            linked_device: None,
        }
    }
}

/// A command that may be sent, with the decision it was based on.
#[derive(Debug)]
pub struct Approval {
    pub approved: Approved<AiAction>,
    pub decision: Decision,
    /// What the person asked to remember, for a card that allowed it.
    pub remember: Option<Remember>,
}

/// The audit side of one action: every text is redacted before it is written
/// (RL-03), and a write that fails is a refusal.
struct Trail<'a> {
    log: &'a dyn ActionLog,
    redactor: &'a (dyn Redactor + Sync),
    action_id: &'a str,
    connection: &'a str,
}

impl Trail<'_> {
    fn text(&self, raw: &str) -> Result<String, Rejection> {
        self.redactor
            .redact(raw)
            .map_err(|_| Rejection::AuditFailed)
    }

    fn write(&self, event_type: EventType, actor: Actor, payload: Value) -> Result<(), Rejection> {
        self.log
            .append(ActionEvent {
                action_id: self.action_id.to_owned(),
                connection: self.connection.to_owned(),
                event_type,
                actor,
                payload,
            })
            .map_err(|_| Rejection::AuditFailed)
    }

    fn proposed(&self, p: &Proposal<'_>) -> Result<(), Rejection> {
        let rollback = p.rollback.map(|r| self.text(r)).transpose()?;
        let model = if p.model.is_empty() {
            None
        } else {
            Some(p.model)
        };
        self.write(
            EventType::ActionProposed,
            if p.suggestion.is_some() {
                Actor::User
            } else {
                Actor::Ai
            },
            json!({
                "kind": p.kind,
                "channel": p.channel,
                "command": self.text(p.text)?,
                "purpose": self.text(p.purpose)?,
                "expected_effect": self.text(p.expected_effect)?,
                "rollback": rollback,
                "source": if p.suggestion.is_some() { "suggestion" } else { "ai" },
                "suggestion_id": p.suggestion,
                "model": model,
            }),
        )
    }

    fn decided(&self, gate: &Gate<'_>, d: &Decision) -> Result<(), Rejection> {
        let rule_ids: Vec<&str> = match &d.hit {
            RuleHit::None => Vec::new(),
            RuleHit::Allow(id) | RuleHit::Ask(id) | RuleHit::Deny(id) => vec![id.as_str()],
        };
        let deny = match &d.verdict {
            Verdict::Deny(why) => Some(deny_label(why)),
            _ => None,
        };
        self.write(
            EventType::ActionDecided,
            Actor::System,
            json!({
                "risk": d.risk.label(),
                "verdict": verdict_label(&d.verdict),
                "mode": mode_label(gate.mode),
                "console_state": gate.console_state,
                "rule_ids": rule_ids,
                "deny_reason": deny,
            }),
        )
    }

    /// Best effort: the action is refused whether or not this lands, and a
    /// refusal sends nothing.
    fn rejected(&self, actor: Actor, by: &str, reason: Option<&str>) {
        let reason = reason.and_then(|r| self.text(r).ok());
        let _ = self.write(
            EventType::ActionRejected,
            actor,
            json!({"by": by, "reason": reason}),
        );
    }
}

fn verdict_label(v: &Verdict) -> &'static str {
    match v {
        Verdict::Allow => "allow",
        Verdict::Ask => "ask",
        Verdict::AskStrong => "ask_strong",
        Verdict::Deny(_) => "deny",
    }
}

fn deny_label(why: &DenyReason) -> &'static str {
    match why {
        DenyReason::ObserveMode => "observe_mode",
        DenyReason::ConsoleState => "console_state",
        DenyReason::Forbidden => "forbidden",
        DenyReason::Rule(_) => "rule",
    }
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Observe => "observe",
        Mode::Ask => "ask",
        Mode::Auto => "auto",
    }
}

/// What the model is told when the decision refuses.
fn rejection_for(why: &DenyReason, gate: &Gate<'_>) -> Rejection {
    match why {
        DenyReason::ObserveMode => Rejection::ObserveMode,
        DenyReason::ConsoleState => {
            Rejection::ConsoleState(gate.console_state.unwrap_or("unknown").to_owned())
        }
        DenyReason::Forbidden => Rejection::Forbidden,
        DenyReason::Rule(id) => Rejection::RuleDenied(id.clone()),
    }
}

/// Cancels the pending token when the wait ends any way at all, including when
/// the future is dropped by a stop.
struct PendingGuard<'a> {
    book: &'a Mutex<ApprovalBook>,
    id: &'a str,
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        let mut book = self.book.lock().unwrap_or_else(PoisonError::into_inner);
        book.cancel(self.id);
    }
}

fn card_of(card: &PendingCard, p: &Proposal<'_>, gate: &Gate<'_>) -> Card {
    Card {
        action: card.action.clone(),
        risk: card.risk,
        strong: card.strong,
        nonce: card.nonce.as_str().to_owned(),
        call_id: p.call_id.to_owned(),
        channel: p.channel.to_owned(),
        dirty: gate.console_state == Some("shell_dirty"),
        can_remember: p.kind == "run_command" && p.suggestion.is_none() && !card.strong,
        purpose: p.purpose.to_owned(),
        expected_effect: p.expected_effect.to_owned(),
        rollback: p.rollback.map(str::to_owned),
        linked_device: p.linked_device.map(str::to_owned),
    }
}

/// Decide the command and, when the decision says so, put it to the person.
#[allow(clippy::too_many_arguments)]
pub async fn approve(
    book: &Mutex<ApprovalBook>,
    gate: &Gate<'_>,
    action_id: &str,
    proposal: &Proposal<'_>,
    log: &dyn ActionLog,
    redactor: &(dyn Redactor + Sync),
    approvals: &dyn Approvals,
    nonces: &mut (dyn FnMut() -> Nonce + Send),
    cancel: Arc<AtomicBool>,
) -> Result<Approval, Rejection> {
    let trail = Trail {
        log,
        redactor,
        action_id,
        connection: proposal.connection,
    };
    let ctx = gate.context();
    let source = proposal.source();
    let decision = match proposal.fixed {
        Some(risk) => decide_fixed(risk, source, &ctx),
        None => decide(proposal.text, source, &ctx),
    };
    trail.proposed(proposal)?;
    trail.decided(gate, &decision)?;
    let observed = matches!(decision.verdict, Verdict::Deny(DenyReason::ObserveMode));
    if gate.r0_only && decision.risk != Risk::R0 && !observed {
        trail.rejected(Actor::System, "system", Some("inline_r0_only"));
        return Err(Rejection::InlineR0Only);
    }
    if let Verdict::Deny(why) = &decision.verdict {
        trail.rejected(Actor::System, "system", Some(deny_label(why)));
        return Err(rejection_for(why, gate));
    }
    let needs_rollback = proposal.fixed.is_none() && proposal.suggestion.is_none();
    if decision.risk == Risk::R2 && proposal.rollback.is_none() && needs_rollback {
        trail.rejected(Actor::System, "system", Some("rollback_required"));
        return Err(Rejection::RollbackRequired);
    }
    let action = AiAction {
        id: action_id.to_owned(),
        connection: proposal.connection.to_owned(),
        command: proposal.text.to_owned(),
    };
    let outcome = {
        let mut guard = book.lock().unwrap_or_else(PoisonError::into_inner);
        match proposal.fixed {
            Some(risk) => guard.submit_fixed(action, risk, source, &ctx, nonces()),
            None => guard.submit(action, source, &ctx, nonces()),
        }
    };
    let outcome = outcome.map_err(|_| Rejection::AuditFailed)?.1;
    match outcome {
        Outcome::Approved(approved) => Ok(Approval {
            approved,
            decision,
            remember: None,
        }),
        Outcome::Denied(why) => Err(rejection_for(&why, gate)),
        Outcome::Pending(card) => {
            let _guard = PendingGuard {
                book,
                id: action_id,
            };
            let (approved, remember) = ask_person(
                book, gate, proposal, &trail, approvals, nonces, cancel, card,
            )
            .await?;
            Ok(Approval {
                approved,
                decision,
                remember,
            })
        }
    }
}

/// Redeem a card the switch to `mode` lets go: decided again in that mode.
fn release(
    book: &Mutex<ApprovalBook>,
    gate: &Gate<'_>,
    card: &PendingCard,
    nonce: &str,
    mode: Mode,
) -> Result<Approved<AiAction>, ApprovalError> {
    let ctx = Context {
        mode,
        ..gate.context()
    };
    let mut guard = book.lock().unwrap_or_else(PoisonError::into_inner);
    guard.redeem_released(&card.action.id, nonce, &ctx)
}

/// Show the card and wait. A card shown again (an edit that raised the risk)
/// is a new card with a new token.
#[allow(clippy::too_many_arguments)]
async fn ask_person(
    book: &Mutex<ApprovalBook>,
    gate: &Gate<'_>,
    proposal: &Proposal<'_>,
    trail: &Trail<'_>,
    approvals: &dyn Approvals,
    nonces: &mut (dyn FnMut() -> Nonce + Send),
    cancel: Arc<AtomicBool>,
    mut card: PendingCard,
) -> Result<(Approved<AiAction>, Option<Remember>), Rejection> {
    let ctx = gate.context();
    loop {
        let answer = approvals
            .ask(card_of(&card, proposal, gate), cancel.clone())
            .await;
        let (nonce, acknowledged, edited, remember) = match answer {
            Answer::Reject { reason } => {
                trail.rejected(Actor::User, "user", Some(&reason));
                return Err(Rejection::RejectedByUser(reason));
            }
            Answer::Released { nonce, mode } => {
                match release(book, gate, &card, &nonce, mode) {
                    Ok(approved) => return Ok((approved, None)),
                    // Still needs the person (R2, or no mode that allows it): the
                    // card is shown again, nothing was approved.
                    Err(ApprovalError::NotReleasable) => continue,
                    Err(ApprovalError::Denied(why)) => {
                        trail.rejected(Actor::System, "system", Some(deny_label(&why)));
                        return Err(rejection_for(&why, gate));
                    }
                    Err(_) => {
                        trail.rejected(Actor::User, "user", None);
                        return Err(Rejection::RejectedByUser("未确认".to_owned()));
                    }
                }
            }
            Answer::Approve {
                nonce,
                acknowledged,
                edited,
                remember,
            } => (nonce, acknowledged, edited, remember),
        };
        let id = card.action.id.clone();
        let redeemed = {
            let mut guard = book.lock().unwrap_or_else(PoisonError::into_inner);
            match &edited {
                Some(text) => guard.redeem_edited(&id, &nonce, text, acknowledged, &ctx, nonces()),
                None => guard.redeem(&id, &nonce, acknowledged, &ctx),
            }
        };
        match redeemed {
            Ok(approved) => {
                let allowed = card.risk < Risk::R2
                    && proposal.kind == "run_command"
                    && proposal.suggestion.is_none();
                return Ok((approved, remember.filter(|_| allowed)));
            }
            Err(ApprovalError::Reconfirm(next)) => card = next,
            Err(ApprovalError::Denied(why)) => {
                trail.rejected(Actor::System, "system", Some(deny_label(&why)));
                return Err(rejection_for(&why, gate));
            }
            // A window cannot produce these: the approve button is disabled
            // until the tick. They count as a refusal, never as an approval.
            Err(_) => {
                trail.rejected(Actor::User, "user", None);
                return Err(Rejection::RejectedByUser("未确认".to_owned()));
            }
        }
    }
}
