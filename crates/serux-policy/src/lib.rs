//! Risk classification, rules and mode decisions; pure, no I/O. See DESIGN.md section 4.2.
//!
//! `analyze` is the first step (DESIGN.md 4.8.2): it cuts a command line into
//! commands, takes redirects out of the arguments, strips `sudo`, `env` and the
//! other wrappers, and marks what it does not understand. Classification and
//! the decision build on it.

mod approved;
mod classify;
mod command;
mod decide;
mod entries;
mod error;
mod keys;
mod lexer;
mod parse;
mod paths;
mod remember;
mod rules;
mod table;
mod wrappers;

#[cfg(test)]
mod approved_tests;
#[cfg(test)]
mod classify_cases;
#[cfg(test)]
mod classify_tests;
#[cfg(test)]
mod decide_tests;
#[cfg(test)]
mod lexer_tests;

pub use approved::{
    AiAction, ApprovalBook, ApprovalError, Approved, Approver, Nonce, Outcome, PendingCard,
};
pub use classify::{
    classify, classify_command, classify_with, Classification, CommandRisk, ProfileRule,
};
pub use command::{Command, Connector, RedirOp, Redirect, Word, Wrapper};
pub use decide::{
    decide, decide_fixed, ConsoleAccepts, Context, Decision, DenyReason, Source, Verdict,
};
pub use entries::count as table_entry_count;
pub use error::PolicyError;
pub use keys::{classify_keys, parse_key, Key, KeyInput, KeyRefusal, KeyState, MAX_FUNCTION_KEY};
pub use remember::remember_pattern;
pub use rules::{check_rules, match_rules, Rule, RuleHit, RuleWarning, LINUX_SHELL};
pub use wrappers::MAX_WRAPPER_DEPTH;

/// Cuts `input` into commands (DESIGN.md 4.8.2).
///
/// `Err` means the text cannot be cut at all (an open quote, a parenthesis):
/// the whole line is risk `U`. `Ok` lists every command, including the ones
/// inside `$(...)`, in line order; a command that is not understood has
/// `unclassifiable` set and is `U` on its own, so the commands next to it are
/// still judged and a forbidden one is never hidden behind an unclear one.
pub fn analyze(input: &str) -> Result<Vec<Command>, PolicyError> {
    parse::commands(input, 0)
}
