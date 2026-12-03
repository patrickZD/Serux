//! Tests of the decision (T123, AC-160): every cell of the table of DESIGN.md
//! 4.8.4 (mode, risk, rule hit, source), the matching of rules, and the
//! warnings given when rules are loaded. The expected values are written out
//! here from the table, not computed by the code under test.

use serux_types::permission::{Mode, RuleDecision, RuleLayer};
use serux_types::risk::Risk::{self, R0, R1, R2, R3, U};

use crate::{
    check_rules, classify, decide, match_rules, ConsoleAccepts, Context, DenyReason, Rule, RuleHit,
    RuleWarning, Source, Verdict, LINUX_SHELL,
};

/// One command of each level, each with a rule pattern that covers exactly it.
const BY_RISK: [(Risk, &str, &str); 5] = [
    (R0, "ls /tmp", "ls *"),
    (R1, "touch /tmp/a", "touch *"),
    (U, "frobnicate now", "frobnicate *"),
    (R2, "reboot", "reboot"),
    (R3, "rm -rf /", "rm *"),
];

fn rule(decision: RuleDecision, pattern: &str) -> Rule {
    Rule {
        id: format!("{decision:?}-{pattern}"),
        decision,
        console: None,
        pattern: pattern.to_owned(),
        note: String::new(),
        layer: RuleLayer::User,
    }
}

fn run(command: &str, source: Source, mode: Mode, rules: &[Rule]) -> Verdict {
    let ctx = Context {
        mode,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules,
        profile: &[],
    };
    decide(command, source, &ctx).verdict
}

fn deny(reason: DenyReason) -> Verdict {
    Verdict::Deny(reason)
}

#[test]
fn the_commands_of_the_matrix_have_the_levels_they_stand_for() {
    for (risk, command, _) in BY_RISK {
        assert_eq!(classify(command).risk, risk, "{command}");
    }
}

// --- the table of 4.8.4, no rule ------------------------------------------------

#[test]
fn observe_mode_refuses_everything_the_model_sends() {
    for (risk, command, _) in BY_RISK {
        assert_eq!(
            run(command, Source::Ai, Mode::Observe, &[]),
            deny(DenyReason::ObserveMode),
            "{risk:?}"
        );
    }
}

#[test]
fn a_click_in_observe_mode_follows_its_own_column() {
    let want = [
        (R0, Verdict::Allow),
        (R1, Verdict::Allow),
        (U, Verdict::Ask),
        (R2, Verdict::AskStrong),
        (R3, deny(DenyReason::Forbidden)),
    ];
    for ((risk, command, _), (same, verdict)) in BY_RISK.iter().zip(want) {
        assert_eq!(*risk, same);
        assert_eq!(
            run(command, Source::UserClickedSuggestion, Mode::Observe, &[]),
            verdict,
            "{risk:?}"
        );
    }
}

#[test]
fn ask_mode_runs_reads_alone_and_asks_for_the_rest() {
    let want = [
        (R0, Verdict::Allow),
        (R1, Verdict::Ask),
        (U, Verdict::Ask),
        (R2, Verdict::AskStrong),
        (R3, deny(DenyReason::Forbidden)),
    ];
    for ((_, command, _), (risk, verdict)) in BY_RISK.iter().zip(want) {
        assert_eq!(
            run(command, Source::Ai, Mode::Ask, &[]),
            verdict,
            "{risk:?}"
        );
    }
}

#[test]
fn auto_mode_also_runs_r1_and_u_alone_and_never_r2_or_r3() {
    // T180 (maintainer 2026-12-03): auto runs what the table cannot class as well.
    let want = [
        (R0, Verdict::Allow),
        (R1, Verdict::Allow),
        (U, Verdict::Allow),
        (R2, Verdict::AskStrong),
        (R3, deny(DenyReason::Forbidden)),
    ];
    for ((_, command, _), (risk, verdict)) in BY_RISK.iter().zip(want) {
        assert_eq!(
            run(command, Source::Ai, Mode::Auto, &[]),
            verdict,
            "{risk:?}"
        );
    }
}

#[test]
fn a_click_in_ask_or_auto_mode_is_the_confirmation_for_r0_and_r1_only() {
    for mode in [Mode::Ask, Mode::Auto] {
        let click = |c| run(c, Source::UserClickedSuggestion, mode, &[]);
        assert_eq!(click("ls /tmp"), Verdict::Allow, "{mode:?}");
        assert_eq!(click("touch /tmp/a"), Verdict::Allow, "{mode:?}");
        // U is asked in `ask`; `auto` runs it with or without the click.
        let unknown = if mode == Mode::Auto {
            Verdict::Allow
        } else {
            Verdict::Ask
        };
        assert_eq!(click("frobnicate now"), unknown, "{mode:?}");
        assert_eq!(click("reboot"), Verdict::AskStrong, "{mode:?}");
        assert_eq!(click("rm -rf /"), deny(DenyReason::Forbidden), "{mode:?}");
    }
}

// --- a rule hit, every cell ------------------------------------------------------

#[test]
fn a_deny_rule_refuses_everything_below_r3_whatever_the_mode_and_source() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Observe] {
        for source in [Source::Ai, Source::UserClickedSuggestion] {
            if mode == Mode::Observe && source == Source::Ai {
                continue;
            }
            for (risk, command, pattern) in BY_RISK {
                let rules = [rule(RuleDecision::Deny, pattern)];
                let got = run(command, source, mode, &rules);
                let want = if risk == R3 {
                    deny(DenyReason::Forbidden)
                } else {
                    deny(DenyReason::Rule(format!("Deny-{pattern}")))
                };
                assert_eq!(got, want, "{mode:?} {source:?} {risk:?}");
            }
        }
    }
}

#[test]
fn an_ask_rule_asks_even_for_a_read_and_even_after_a_click() {
    for mode in [Mode::Ask, Mode::Auto] {
        for source in [Source::Ai, Source::UserClickedSuggestion] {
            for (risk, command, pattern) in BY_RISK {
                let rules = [rule(RuleDecision::Ask, pattern)];
                let got = run(command, source, mode, &rules);
                let want = match risk {
                    R0 | R1 | U => Verdict::Ask,
                    R2 => Verdict::AskStrong,
                    R3 => deny(DenyReason::Forbidden),
                };
                assert_eq!(got, want, "{mode:?} {source:?} {risk:?}");
            }
        }
    }
}

#[test]
fn an_allow_rule_lets_r0_r1_and_u_run_and_never_lowers_r2_or_r3() {
    for mode in [Mode::Ask, Mode::Auto] {
        for source in [Source::Ai, Source::UserClickedSuggestion] {
            for (risk, command, pattern) in BY_RISK {
                let rules = [rule(RuleDecision::Allow, pattern)];
                let got = run(command, source, mode, &rules);
                let want = match risk {
                    R0 | R1 | U => Verdict::Allow,
                    R2 => Verdict::AskStrong,
                    R3 => deny(DenyReason::Forbidden),
                };
                assert_eq!(got, want, "{mode:?} {source:?} {risk:?}");
            }
        }
    }
}

#[test]
fn an_allow_rule_does_not_help_in_observe_mode_for_the_model() {
    for (_, command, pattern) in BY_RISK {
        let rules = [rule(RuleDecision::Allow, pattern)];
        assert_eq!(
            run(command, Source::Ai, Mode::Observe, &rules),
            deny(DenyReason::ObserveMode)
        );
    }
}

#[test]
fn deny_beats_ask_and_ask_beats_allow() {
    let both = [
        rule(RuleDecision::Allow, "touch *"),
        rule(RuleDecision::Ask, "touch *"),
    ];
    assert_eq!(
        run("touch /tmp/a", Source::Ai, Mode::Auto, &both),
        Verdict::Ask
    );
    let all = [
        rule(RuleDecision::Allow, "touch *"),
        rule(RuleDecision::Ask, "touch *"),
        rule(RuleDecision::Deny, "touch *"),
    ];
    assert!(matches!(
        run("touch /tmp/a", Source::Ai, Mode::Auto, &all),
        Verdict::Deny(DenyReason::Rule(_))
    ));
}

#[test]
fn the_console_not_taking_a_command_refuses_it_before_anything_else() {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::No,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    for (_, command, _) in BY_RISK {
        assert_eq!(
            decide(command, Source::Ai, &ctx).verdict,
            deny(DenyReason::ConsoleState),
            "{command}"
        );
    }
    // Observe is looked at first: the model may not send, whatever the console says.
    let observe = Context {
        mode: Mode::Observe,
        ..ctx
    };
    assert_eq!(
        decide("ls", Source::Ai, &observe).verdict,
        deny(DenyReason::ObserveMode)
    );
}

#[test]
fn the_decision_says_what_it_was_based_on() {
    let rules = [rule(RuleDecision::Allow, "touch *")];
    let ctx = Context {
        mode: Mode::Ask,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &rules,
        profile: &[],
    };
    let d = decide("touch /tmp/a", Source::Ai, &ctx);
    assert_eq!(d.risk, R1);
    assert_eq!(d.hit, RuleHit::Allow("Allow-touch *".to_owned()));
    assert_eq!(d.verdict, Verdict::Allow);
    assert_eq!(d.classification.commands.len(), 1);
}

// --- what a rule covers ---------------------------------------------------------

fn hit(rules: &[Rule], line: &str) -> RuleHit {
    let commands = crate::analyze(line).unwrap_or_default();
    match_rules(rules, LINUX_SHELL, &commands)
}

#[test]
fn a_pattern_matches_the_words_of_the_command() {
    let rules = [rule(RuleDecision::Allow, "systemctl restart *")];
    assert!(matches!(
        hit(&rules, "systemctl restart nginx"),
        RuleHit::Allow(_)
    ));
    assert!(matches!(
        hit(&rules, "systemctl restart"),
        RuleHit::Allow(_)
    ));
    assert!(matches!(
        hit(&rules, "/usr/bin/systemctl restart nginx"),
        RuleHit::Allow(_)
    ));
    assert_eq!(hit(&rules, "systemctl stop nginx"), RuleHit::None);
    assert_eq!(hit(&rules, "systemctl"), RuleHit::None);
}

#[test]
fn a_pattern_without_a_star_matches_exactly_those_words() {
    let rules = [rule(RuleDecision::Allow, "uname -a")];
    assert!(matches!(hit(&rules, "uname -a"), RuleHit::Allow(_)));
    assert_eq!(hit(&rules, "uname -a -r"), RuleHit::None);
    assert_eq!(hit(&rules, "uname"), RuleHit::None);
}

#[test]
fn a_rule_sees_the_command_after_its_wrappers() {
    let rules = [rule(RuleDecision::Allow, "systemctl restart *")];
    assert!(matches!(
        hit(&rules, "sudo systemctl restart nginx"),
        RuleHit::Allow(_)
    ));
}

#[test]
fn a_rule_is_never_matched_by_a_word_it_cannot_be_sure_of() {
    let rules = [rule(RuleDecision::Allow, "systemctl restart nginx")];
    assert_eq!(hit(&rules, "systemctl restart $SVC"), RuleHit::None);
    assert_eq!(hit(&rules, "$CMD restart nginx"), RuleHit::None);
    let star = [rule(RuleDecision::Allow, "echo *")];
    assert_eq!(hit(&star, "echo $(id)"), RuleHit::None);
}

#[test]
fn an_allow_rule_must_cover_every_command_of_the_line() {
    let rules = [rule(RuleDecision::Allow, "ls *")];
    assert!(matches!(hit(&rules, "ls /tmp"), RuleHit::Allow(_)));
    assert!(matches!(hit(&rules, "ls /tmp; ls /var"), RuleHit::Allow(_)));
    assert_eq!(hit(&rules, "ls /tmp; reboot"), RuleHit::None);
    assert_eq!(hit(&rules, "ls /tmp | frobnicate"), RuleHit::None);
    let two = [
        rule(RuleDecision::Allow, "ls *"),
        rule(RuleDecision::Allow, "wc *"),
    ];
    assert!(matches!(hit(&two, "ls /tmp | wc -l"), RuleHit::Allow(_)));
}

#[test]
fn a_deny_or_ask_rule_that_covers_one_part_holds_for_the_whole_line() {
    let deny_rule = [rule(RuleDecision::Deny, "reboot")];
    assert!(matches!(hit(&deny_rule, "ls; reboot"), RuleHit::Deny(_)));
    let ask_rule = [rule(RuleDecision::Ask, "ls *")];
    assert!(matches!(hit(&ask_rule, "echo a; ls /tmp"), RuleHit::Ask(_)));
}

#[test]
fn a_rule_for_another_console_or_with_a_bad_pattern_does_nothing() {
    let mut other = rule(RuleDecision::Deny, "ls *");
    other.console = Some("uboot".to_owned());
    assert_eq!(hit(&[other], "ls /tmp"), RuleHit::None);
    let mut this = rule(RuleDecision::Deny, "ls *");
    this.console = Some(LINUX_SHELL.to_owned());
    assert!(matches!(hit(&[this], "ls /tmp"), RuleHit::Deny(_)));
    for bad in ["", "   ", "*", "ls * -l", "l* x"] {
        assert_eq!(
            hit(&[rule(RuleDecision::Deny, bad)], "ls /tmp"),
            RuleHit::None,
            "{bad:?}"
        );
    }
}

#[test]
fn an_unclear_command_is_covered_by_no_rule() {
    let rules = [rule(RuleDecision::Allow, "bash *")];
    assert_eq!(hit(&rules, "bash -c ls"), RuleHit::None);
}

// --- warnings when rules are loaded -------------------------------------------

#[test]
fn an_allow_rule_on_a_high_risk_command_is_warned_about() {
    let rules = [
        rule(RuleDecision::Allow, "reboot"),
        rule(RuleDecision::Allow, "rm -rf /"),
        rule(RuleDecision::Allow, "ls *"),
        rule(RuleDecision::Deny, "reboot"),
        rule(RuleDecision::Ask, "reboot"),
    ];
    let warnings = check_rules(&rules, |line| classify(line).risk);
    let on_high: Vec<&str> = warnings
        .iter()
        .filter_map(|w| match w {
            RuleWarning::AllowOnHighRisk { id, .. } => Some(id.as_str()),
            RuleWarning::BadPattern { .. } => None,
        })
        .collect();
    assert_eq!(on_high, vec!["Allow-reboot", "Allow-rm -rf /"]);
}

#[test]
fn a_bad_pattern_is_warned_about() {
    let warnings = check_rules(&[rule(RuleDecision::Allow, "ls * -l")], |line| {
        classify(line).risk
    });
    assert!(matches!(
        warnings.as_slice(),
        [RuleWarning::BadPattern { .. }]
    ));
}

#[test]
fn a_warned_allow_rule_has_no_effect_on_the_decision() {
    let rules = [
        rule(RuleDecision::Allow, "reboot"),
        rule(RuleDecision::Allow, "rm *"),
    ];
    for mode in [Mode::Ask, Mode::Auto] {
        assert_eq!(run("reboot", Source::Ai, mode, &rules), Verdict::AskStrong);
        assert_eq!(
            run("rm -rf /", Source::Ai, mode, &rules),
            deny(DenyReason::Forbidden)
        );
    }
}

#[test]
fn an_allow_rule_for_a_service_does_not_cover_the_ones_that_cut_the_link() {
    // `systemctl restart *` is R1 for most services; for `sshd` the table says R2 and
    // the rule cannot lower that.
    let rules = [rule(RuleDecision::Allow, "systemctl restart *")];
    assert_eq!(
        run("systemctl restart nginx", Source::Ai, Mode::Ask, &rules),
        Verdict::Allow
    );
    assert_eq!(
        run("systemctl restart sshd", Source::Ai, Mode::Ask, &rules),
        Verdict::AskStrong
    );
}

#[test]
fn a_profile_rule_raises_the_level_the_decision_reads() {
    use crate::ProfileRule;
    let profile = [ProfileRule {
        program: "ls".to_owned(),
        sub: vec![],
        risk: R2,
    }];
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &profile,
    };
    assert_eq!(
        decide("ls /tmp", Source::Ai, &ctx).verdict,
        Verdict::AskStrong
    );
}
