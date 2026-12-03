//! The decision for one AI action (DESIGN.md 4.8.4), line for line.
//!
//! The decision reads the command text, the console state, the mode, the profile
//! and the rules. It does not read what the model says about the command: the
//! purpose and the expected effect are for the person to read (RL-04).

use serux_types::permission::Mode;
use serux_types::risk::Risk;

use crate::analyze;
use crate::classify::{classify_with, Classification, ProfileRule};
use crate::command::Command;
use crate::rules::{match_rules, Rule, RuleHit};

/// Where an action comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The model asked for it.
    Ai,
    /// The person clicked "run" on a command the model suggested (ADR-0042).
    UserClickedSuggestion,
}

/// Why an action is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenyReason {
    /// `observe` mode refuses what the model sends.
    ObserveMode,
    /// The console is not in a state that takes a command.
    ConsoleState,
    /// R3: never sent.
    Forbidden,
    /// A rule says no; its id.
    Rule(String),
}

/// What happens to an action (DESIGN.md 4.8.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Show a card and ask.
    Ask,
    /// Ask on its own: the card has the acknowledgement, no rule and no mode skips it (RL-02).
    AskStrong,
    Deny(DenyReason),
}

/// The state of the console the action is for, as far as the decision cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleAccepts {
    /// It takes a command now: a prompt, or an SSH exec channel that has no state.
    Yes,
    No,
}

/// Everything the decision reads.
#[derive(Debug, Clone)]
pub struct Context<'a> {
    pub mode: Mode,
    pub console: ConsoleAccepts,
    /// The console kind, for rules limited to one (`linux_shell`).
    pub console_kind: &'a str,
    /// Rules of every layer, in any order.
    pub rules: &'a [Rule],
    /// The console profile's own classifications; they only raise.
    pub profile: &'a [ProfileRule],
}

/// The answer, with what it was based on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub verdict: Verdict,
    pub risk: Risk,
    pub hit: RuleHit,
    pub classification: Classification,
}

/// Decide what to do with `command` (DESIGN.md 4.8.4).
pub fn decide(command: &str, source: Source, ctx: &Context<'_>) -> Decision {
    let classification = classify_with(command, ctx.profile);
    let risk = classification.risk;
    let commands = analyze(command).unwrap_or_default();
    let (verdict, hit) = verdict_for(&commands, source, risk, ctx);
    Decision {
        verdict,
        risk,
        hit,
        classification,
    }
}

/// Decide an action whose level is already known, such as keys (DESIGN.md
/// 4.8.2): the same matrix as a command, with no rules, because rules are
/// written about command lines and a key has none.
pub fn decide_fixed(risk: Risk, source: Source, ctx: &Context<'_>) -> Decision {
    let (verdict, hit) = verdict_for(&[], source, risk, ctx);
    Decision {
        verdict,
        risk,
        hit,
        classification: Classification {
            risk,
            commands: Vec::new(),
            unparsed: None,
        },
    }
}

fn verdict_for(
    commands: &[Command],
    source: Source,
    risk: Risk,
    ctx: &Context<'_>,
) -> (Verdict, RuleHit) {
    // observe mode refuses every action the model sends; a click is another source.
    if ctx.mode == Mode::Observe && source != Source::UserClickedSuggestion {
        return (Verdict::Deny(DenyReason::ObserveMode), RuleHit::None);
    }
    if ctx.console == ConsoleAccepts::No {
        return (Verdict::Deny(DenyReason::ConsoleState), RuleHit::None);
    }
    if risk == Risk::R3 {
        return (Verdict::Deny(DenyReason::Forbidden), RuleHit::None);
    }
    let hit = match_rules(ctx.rules, ctx.console_kind, commands);
    if let RuleHit::Deny(id) = &hit {
        return (Verdict::Deny(DenyReason::Rule(id.clone())), hit);
    }
    // No rule and no mode can lower R2.
    if risk == Risk::R2 {
        return (Verdict::AskStrong, hit);
    }
    if matches!(hit, RuleHit::Ask(_)) {
        return (Verdict::Ask, hit);
    }
    // The click is the confirmation for R0 and R1.
    if source == Source::UserClickedSuggestion && matches!(risk, Risk::R0 | Risk::R1) {
        return (Verdict::Allow, hit);
    }
    if matches!(hit, RuleHit::Allow(_)) {
        return (Verdict::Allow, hit);
    }
    let verdict = match (risk, ctx.mode) {
        (Risk::R0, _) | (Risk::R1 | Risk::U, Mode::Auto) => Verdict::Allow,
        // R1 and U in ask mode. `auto` runs U as well (maintainer 2026-12-03,
        // DESIGN.md 4.8.1); R2 and R3 were settled above and no mode lowers them.
        _ => Verdict::Ask,
    };
    (verdict, hit)
}
