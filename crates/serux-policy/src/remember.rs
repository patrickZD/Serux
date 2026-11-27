//! The pattern of an "don't ask again" rule (DESIGN.md 3.2, 4.8.3, AC-167).
//!
//! The rule is made from what the person approved, never from model text. It
//! only covers one simple command, so a line with `;` or a pipe never earns a
//! rule that would let the next such line through. A level R2 or R3 never gets
//! one (RL-02): the card has no such choice, and an allow rule on them is
//! ignored anyway.

use serux_types::risk::Risk;

use crate::classify::classify;
use crate::entries;

/// The rule pattern for `command`, or `None` when no rule may be made from it.
///
/// A command of the table gets its entry words and `*` (`systemctl restart *`).
/// A program the table does not know (`U`) gets exactly the words that were
/// approved, with no `*`.
pub fn remember_pattern(command: &str) -> Option<String> {
    let class = classify(command);
    if class.unparsed.is_some() || class.risk >= Risk::R2 {
        return None;
    }
    let [one] = class.commands.as_slice() else {
        return None;
    };
    let cmds = crate::analyze(command).ok()?;
    let [cmd] = cmds.as_slice() else {
        return None;
    };
    if cmd.unclassifiable.is_some()
        || !cmd.redirects.is_empty()
        || cmd.argv.iter().any(|w| w.dynamic)
    {
        return None;
    }
    match one.entry.and_then(entries::label) {
        Some(label) => Some(format!("{label} *")),
        None => {
            let words: Vec<&str> = cmd.argv.iter().map(|w| w.text.as_str()).collect();
            let program = words.first()?;
            let base = program.rsplit('/').next().unwrap_or(program);
            let rest = words[1..].join(" ");
            Some(if rest.is_empty() {
                base.to_owned()
            } else {
                format!("{base} {rest}")
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_command_gets_its_entry_words_and_a_star() {
        assert_eq!(
            remember_pattern("systemctl restart systemd-resolved").as_deref(),
            Some("systemctl restart *")
        );
        assert_eq!(remember_pattern("ls -la /tmp").as_deref(), Some("ls *"));
    }

    #[test]
    fn an_unknown_program_gets_exactly_what_was_approved() {
        assert_eq!(
            remember_pattern("frobnicate --fast").as_deref(),
            Some("frobnicate --fast")
        );
    }

    #[test]
    fn no_rule_for_a_line_with_more_than_one_command_or_a_redirect() {
        assert_eq!(remember_pattern("ls; frobnicate"), None);
        assert_eq!(remember_pattern("ls | grep x"), None);
        assert_eq!(remember_pattern("ls > out.txt"), None);
    }

    #[test]
    fn no_rule_for_a_word_the_shell_would_change() {
        assert_eq!(remember_pattern("frobnicate $HOME"), None);
    }

    #[test]
    fn no_rule_for_r2_or_r3() {
        assert_eq!(remember_pattern("reboot"), None);
        assert_eq!(remember_pattern("rm -rf /"), None);
    }
}
