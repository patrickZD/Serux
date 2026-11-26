//! Rules and how they are matched (DESIGN.md 4.8.3).
//!
//! A rule matches the commands of a line by their words: `systemctl restart *`
//! matches `systemctl restart nginx`. It matches what a command is after its
//! wrappers are taken off, and it never matches text it cannot be sure of.
//! Every command of a line must be covered, so one allowed command cannot carry
//! a second one along with it.

use serux_types::permission::{RuleDecision, RuleLayer};

use crate::command::Command;

/// The console kinds a rule can be limited to. `None` in a rule means any.
pub const LINUX_SHELL: &str = "linux_shell";

/// One rule (DESIGN.md 4.8.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    pub decision: RuleDecision,
    /// A console profile kind or id. `None` matches every console.
    pub console: Option<String>,
    /// The words that start the command; a last `*` stands for any more arguments.
    pub pattern: String,
    pub note: String,
    pub layer: RuleLayer,
}

/// What the rules say about one command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleHit {
    None,
    Allow(String),
    Ask(String),
    Deny(String),
}

/// Why a rule was not taken as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleWarning {
    /// An `allow` rule that matches a command the table gives R2 or R3. It has no
    /// effect: no rule can lower those (DESIGN.md 4.8.3, RL-02).
    AllowOnHighRisk {
        id: String,
        risk: serux_types::risk::Risk,
    },
    /// A rule whose pattern is empty or has `*` anywhere but at the end.
    BadPattern { id: String },
}

/// The words of a pattern, and whether it ends in `*`.
fn words_of(pattern: &str) -> Option<(Vec<&str>, bool)> {
    let mut words: Vec<&str> = pattern.split_whitespace().collect();
    let open = words.last() == Some(&"*");
    if open {
        words.pop();
    }
    let ok = !words.is_empty() && words.iter().all(|w| !w.contains('*'));
    ok.then_some((words, open))
}

fn base_name(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

impl Rule {
    /// Is the pattern one the matcher understands?
    pub fn is_valid(&self) -> bool {
        words_of(&self.pattern).is_some()
    }

    fn console_matches(&self, console: &str) -> bool {
        self.console.as_deref().is_none_or(|c| c == console)
    }

    /// Does this rule cover `cmd`? A command that was not understood is covered by
    /// nothing, and neither is a word that is not literal.
    fn covers(&self, cmd: &Command) -> bool {
        let Some((words, open)) = words_of(&self.pattern) else {
            return false;
        };
        if cmd.unclassifiable.is_some() || cmd.argv.is_empty() {
            return false;
        }
        let argv = &cmd.argv;
        let first_ok = base_name(&argv[0].text) == words[0] && !argv[0].dynamic;
        let length_ok = if open {
            argv.len() >= words.len()
        } else {
            argv.len() == words.len()
        };
        first_ok
            && length_ok
            && words[1..]
                .iter()
                .zip(&argv[1..])
                .all(|(want, got)| !got.dynamic && *want == got.text)
    }
}

/// The strongest decision among `rules` that cover every command of `commands`.
///
/// A rule counts only when it covers all the commands of the line: `allow` for
/// `ls` does not let `ls; frobnicate` through. For `deny` and `ask` it is enough
/// that the rule covers some command: a rule that says no or ask about one part
/// holds for the whole line. `deny` wins over `ask`, `ask` over `allow`.
pub fn match_rules(rules: &[Rule], console: &str, commands: &[Command]) -> RuleHit {
    let live: Vec<&Rule> = rules
        .iter()
        .filter(|r| r.console_matches(console) && r.is_valid())
        .collect();
    let touching = |decision: RuleDecision| {
        live.iter()
            .find(|r| r.decision == decision && commands.iter().any(|c| r.covers(c)))
            .map(|r| r.id.clone())
    };
    if let Some(id) = touching(RuleDecision::Deny) {
        return RuleHit::Deny(id);
    }
    if let Some(id) = touching(RuleDecision::Ask) {
        return RuleHit::Ask(id);
    }
    // Every command needs an allow rule of its own.
    let mut allowed_by: Option<String> = None;
    for cmd in commands {
        let Some(rule) = live
            .iter()
            .find(|r| r.decision == RuleDecision::Allow && r.covers(cmd))
        else {
            return RuleHit::None;
        };
        allowed_by.get_or_insert_with(|| rule.id.clone());
    }
    match allowed_by {
        Some(id) => RuleHit::Allow(id),
        None => RuleHit::None,
    }
}

/// Problems with a set of rules, found when they are loaded (AC-160). `classify`
/// is the risk of a line of one command; it is how an `allow` on a high-risk
/// command is found.
pub fn check_rules(
    rules: &[Rule],
    classify: impl Fn(&str) -> serux_types::risk::Risk,
) -> Vec<RuleWarning> {
    let mut found = Vec::new();
    for rule in rules {
        if !rule.is_valid() {
            found.push(RuleWarning::BadPattern {
                id: rule.id.clone(),
            });
            continue;
        }
        if rule.decision != RuleDecision::Allow {
            continue;
        }
        let probe = rule.pattern.trim_end_matches('*').trim();
        let risk = classify(probe);
        if risk >= serux_types::risk::Risk::R2 {
            found.push(RuleWarning::AllowOnHighRisk {
                id: rule.id.clone(),
                risk,
            });
        }
    }
    found
}
