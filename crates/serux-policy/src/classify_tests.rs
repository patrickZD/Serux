//! Classification tests (T122, AC-159): the cases of `classify_cases`, the
//! coverage of the table by them, and the rule that nothing lowers a level.

use std::collections::HashSet;

use serux_types::risk::Risk::{self, R0, R1, R2, R3, U};

use crate::classify_cases::{self, Case};
use crate::{analyze, classify, classify_with, entries, table_entry_count, ProfileRule};

fn risk_of(line: &str) -> Risk {
    classify(line).risk
}

#[test]
fn every_case_gets_the_risk_it_is_written_with() {
    let mut wrong = Vec::new();
    for (line, want) in classify_cases::all() {
        let got = risk_of(line);
        if got != *want {
            wrong.push(format!("{line:?}: wanted {want:?}, got {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The entries that judge some command of `line`.
fn judging(line: &str) -> Vec<usize> {
    classify(line)
        .commands
        .iter()
        .filter_map(|c| c.entry)
        .collect()
}

#[test]
fn every_entry_of_the_table_judges_at_least_one_case() {
    let used: HashSet<usize> = classify_cases::all()
        .flat_map(|(line, _)| judging(line))
        .collect();
    let missing: Vec<String> = entries::all()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .map(|(_, e)| format!("{} ({:?})", e.name(), e.risk))
        .collect();
    assert!(
        missing.is_empty(),
        "entries no case reaches:\n{}",
        missing.join("\n")
    );
}

/// The program of each command of a line, as the table sees it.
fn programs(line: &str) -> Vec<String> {
    analyze(line)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            c.program()
                .map(|p| p.rsplit('/').next().unwrap_or(p).to_owned())
        })
        .collect()
}

fn same_program(entry_program: &str, line_program: &str) -> bool {
    line_program == entry_program || (entry_program == "mkfs" && line_program.starts_with("mkfs."))
}

#[test]
fn every_r2_and_r3_entry_has_a_near_miss_that_is_judged_lower() {
    let mut without = Vec::new();
    // An entry that is the program as a whole is covered by the test that follows;
    // one with a condition or a sub-word has a use that is not it.
    let particular = |e: &crate::table::Entry| e.is_conditional() || !e.sub.is_empty();
    for (index, entry) in entries::all()
        .enumerate()
        .filter(|(_, e)| e.risk >= R2 && particular(e))
    {
        let miss = classify_cases::all().any(|(line, _)| {
            let result = classify(line);
            let programs = programs(line);
            result.commands.iter().zip(&programs).any(|(c, program)| {
                same_program(entry.program, program)
                    && c.entry != Some(index)
                    && c.risk < entry.risk
            })
        });
        if !miss {
            without.push(entry.name());
        }
    }
    assert!(
        without.is_empty(),
        "no near miss for: {}",
        without.join(", ")
    );
}

/// The same program word as an argument is not the program: reading about a
/// dangerous command is a read, whatever the command is.
#[test]
fn naming_a_dangerous_program_as_an_argument_is_not_running_it() {
    for entry in entries::all().filter(|e| e.risk >= R2) {
        let line = format!("grep {} /var/log/syslog", entry.program);
        assert_eq!(risk_of(&line), R0, "{line}");
        let line = format!("echo {}", entry.program);
        assert_eq!(risk_of(&line), R0, "{line}");
    }
}

#[test]
fn the_table_has_the_number_of_entries_the_design_states() {
    let design =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/DESIGN.md"))
            .expect("DESIGN.md");
    let marker = "内置条目共 ";
    let start = design.find(marker).unwrap_or_else(|| {
        panic!(
            "DESIGN.md 4.8.6 must say \"{marker}N 条\"; the table has {}",
            table_entry_count()
        )
    }) + marker.len();
    let count: usize = design[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .expect("a number");
    assert_eq!(
        table_entry_count(),
        count,
        "update DESIGN.md 4.8.6 or the table"
    );
}

#[test]
fn the_levels_of_the_table_are_in_the_order_r3_r2_r1_r0() {
    let levels: Vec<Risk> = entries::all().map(|e| e.risk).collect();
    let mut sorted = levels.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(
        levels, sorted,
        "an entry of a lower level stands before a higher one"
    );
}

// --- the whole line ---------------------------------------------------------

#[test]
fn a_line_takes_the_highest_of_its_commands() {
    for (line, want) in [
        ("ls; ls; ls", R0),
        ("ls; touch /tmp/a; ls", R1),
        ("ls; frobnicate; touch /tmp/a", U),
        ("ls; frobnicate; reboot", R2),
        ("reboot; rm -rf /", R3),
        ("ls | grep x | wc -l", R0),
    ] {
        assert_eq!(risk_of(line), want, "{line}");
    }
}

#[test]
fn what_is_not_understood_does_not_hide_what_is_next_to_it() {
    // The unclear command is U; the forbidden one beside it still makes the line R3.
    assert_eq!(risk_of("echo $(id); dd if=x of=/dev/mmcblk0"), R3);
    assert_eq!(risk_of("dd if=x of=/dev/mmcblk0; echo $(id)"), R3);
    assert_eq!(risk_of("echo $(id); reboot"), R2);
}

#[test]
fn text_that_cannot_be_read_is_unclear_and_says_why() {
    let c = classify("echo 'a");
    assert_eq!(c.risk, U);
    assert!(c.unparsed.is_some());
    assert!(c.commands.is_empty());
}

#[test]
fn a_command_explains_its_risk() {
    let c = classify("sudo ls > /etc/x");
    let one = &c.commands[0];
    assert_eq!(one.risk, R2);
    assert!(one.raised_by_wrapper);
    assert_eq!(one.redirect, Some(R2));
    assert!(one.entry.is_some());
    assert!(classify("cat x | sh").commands[1].piped_into_interpreter);
}

// --- nothing lowers a level (RL-14) -------------------------------------------

fn rule(program: &str, sub: &[&str], risk: Risk) -> ProfileRule {
    ProfileRule {
        program: program.to_owned(),
        sub: sub.iter().map(|s| (*s).to_owned()).collect(),
        risk,
    }
}

#[test]
fn a_profile_can_raise_a_command() {
    assert_eq!(classify_with("ls /tmp", &[rule("ls", &[], R2)]).risk, R2);
    assert_eq!(
        classify_with(
            "systemctl restart foo",
            &[rule("systemctl", &["restart"], R2)]
        )
        .risk,
        R2
    );
    assert_eq!(classify_with("echo x", &[rule("echo", &[], U)]).risk, U);
}

#[test]
fn a_profile_cannot_lower_anything() {
    // For every case, a rule that says R0 for its program changes nothing.
    let mut changed = Vec::new();
    for (line, _) in classify_cases::all() {
        let plain = classify(line).risk;
        let lowering: Vec<ProfileRule> = programs(line).iter().map(|p| rule(p, &[], R0)).collect();
        if classify_with(line, &lowering).risk != plain {
            changed.push(*line);
        }
    }
    assert!(changed.is_empty(), "lowered: {changed:?}");
}

#[test]
fn a_profile_rule_does_not_apply_to_a_command_it_does_not_name() {
    assert_eq!(classify_with("ls", &[rule("cat", &[], R2)]).risk, R0);
    assert_eq!(
        classify_with("systemctl status x", &[rule("systemctl", &["restart"], R2)]).risk,
        R0
    );
    // A word that is not literal is not matched against a sub-word.
    assert_eq!(
        classify_with("systemctl $A x", &[rule("systemctl", &["restart"], R2)]).risk,
        U
    );
}

#[test]
fn classifying_the_same_line_twice_gives_the_same_answer() {
    for (line, _) in classify_cases::all() {
        assert_eq!(classify(line), classify(line), "{line}");
    }
}

#[test]
fn the_case_lists_are_not_empty_and_have_no_line_twice_with_two_answers() {
    let mut seen: std::collections::HashMap<&str, Risk> = std::collections::HashMap::new();
    for (line, risk) in classify_cases::all() {
        if let Some(before) = seen.insert(line, *risk) {
            assert_eq!(before, *risk, "{line:?} is written with two answers");
        }
    }
    assert!(seen.len() > 300);
    let _: &[Case] = classify_cases::READS;
}
