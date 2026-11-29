//! Tests of profile loading (T130, DESIGN.md 4.6.1): the built-in file loads, and
//! a file with any bad pattern is refused whole.

use crate::{CredentialKind, Profile, ProfileError, ProfileKind, Strategy};

fn linux() -> Profile {
    Profile::linux_posix().expect("the built-in profile loads")
}

/// The built-in text with one line replaced.
fn with(from: &str, to: &str) -> String {
    let text = include_str!("../../../profiles/linux-posix.toml");
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

#[test]
fn profile_the_built_in_linux_posix_loads_with_the_documented_fields() {
    let p = linux();
    assert_eq!(p.id, "linux-posix");
    assert_eq!(p.kind, ProfileKind::LinuxShell);
    assert_eq!(p.line_ending, "\r");
    assert_eq!(p.interrupt, "\u{3}");
    assert_eq!(p.completion.strategy, Strategy::Sentinel);
    assert_eq!(p.completion.fallback, Some(Strategy::Prompt));
}

#[test]
fn profile_prompts_match_the_end_of_the_line_only() {
    let p = linux();
    assert!(p.is_prompt("root@thor:~# "));
    assert!(p.is_prompt("fae@thor:~$ "));
    assert!(!p.is_prompt("root@thor:~# ls"));
    assert!(!p.is_prompt("price is 5$ today"));
}

#[test]
fn profile_credential_prompts_are_told_apart() {
    let p = linux();
    assert_eq!(
        p.credential_prompt("thor login: "),
        Some(CredentialKind::LoginUser)
    );
    assert_eq!(
        p.credential_prompt("Password: "),
        Some(CredentialKind::Password)
    );
    assert_eq!(
        p.credential_prompt("[sudo] password for fae: "),
        Some(CredentialKind::SudoPassword)
    );
    assert_eq!(p.credential_prompt("root@thor:~# "), None);
}

#[test]
fn profile_pager_and_boot_lines_are_recognised() {
    let p = linux();
    assert!(p.is_pager(" --More--(42%)"));
    assert!(p.is_pager("(END)"));
    assert!(!p.is_pager("root@thor:~# "));
    assert!(p.is_boot_line("[    0.000000] Booting Linux on physical CPU 0x0"));
    assert!(p.is_boot_line("[  OK  ] Started Network Time Synchronization."));
    assert!(!p.is_boot_line("total 8"));
}

#[test]
fn profile_a_pattern_that_does_not_compile_rejects_the_whole_file() {
    let cases = [
        (
            "prompt_patterns = ['[$#] $']",
            "prompt_patterns = ['[$#']",
            "prompt_patterns",
        ),
        (
            "pager_patterns = ['--More--', '\\(END\\)']",
            "pager_patterns = ['(']",
            "pager_patterns",
        ),
        ("'^Booting Linux',", "'^Booting (',", "boot_patterns"),
        (
            "pattern = 'login: $'",
            "pattern = 'login: ('",
            "credential_prompts",
        ),
        (
            "end_pattern = '__SRX_E_{nonce}_(\\d+)__'",
            "end_pattern = '__SRX_E_{nonce}_(\\d+__'",
            "end_pattern",
        ),
    ];
    for (from, to, field) in cases {
        let err = Profile::parse(&with(from, to)).expect_err(field);
        assert!(
            matches!(&err, ProfileError::Invalid { field: f, .. } if *f == field),
            "{field}: {err:?}"
        );
    }
}

#[test]
fn profile_a_template_or_pattern_without_its_placeholder_is_refused() {
    let no_cmd = with("{nonce}; {cmd};", "{nonce}; true;");
    assert!(matches!(
        Profile::parse(&no_cmd),
        Err(ProfileError::Invalid {
            field: "template",
            ..
        })
    ));
    let no_nonce = with(
        "begin_pattern = '__SRX_B_{nonce}__'",
        "begin_pattern = '__SRX_B__'",
    );
    assert!(matches!(
        Profile::parse(&no_nonce),
        Err(ProfileError::Invalid {
            field: "begin_pattern",
            ..
        })
    ));
}

#[test]
fn profile_a_newer_schema_or_a_broken_file_is_refused() {
    let newer = with("schema_version = 1", "schema_version = 2");
    assert_eq!(
        Profile::parse(&newer).unwrap_err(),
        ProfileError::UnsupportedSchema(2)
    );
    assert!(matches!(
        Profile::parse("not = [toml"),
        Err(ProfileError::Parse(_))
    ));
    let bad_kind = with("kind = \"linux_shell\"", "kind = \"toaster\"");
    assert!(matches!(
        Profile::parse(&bad_kind),
        Err(ProfileError::Parse(_))
    ));
}

// DESIGN.md 4.6.1 and 4.8.2 (RL-14): `[[classify]]` entries of a profile.

/// The built-in text plus classify entries at the end.
fn with_classify(entries: &str) -> String {
    let text = include_str!("../../../profiles/linux-posix.toml");
    format!("{text}\n{entries}\n")
}

const TWO_ENTRIES: &str = r#"
[[classify]]
risk = "R2"
commands = ["acme-flash", "acme-tool erase"]

[[classify]]
risk = "R1"
commands = ["acme-probe"]
"#;

#[test]
fn profile_the_built_in_file_has_no_classify_entries() {
    assert!(linux().classify_rules().is_empty());
}

#[test]
fn profile_classify_entries_are_read_into_policy_rules() {
    use serux_policy::ProfileRule;
    use serux_types::risk::Risk;
    let p = Profile::parse(&with_classify(TWO_ENTRIES)).expect("loads");
    let rule = |program: &str, sub: &[&str], risk| ProfileRule {
        program: program.to_owned(),
        sub: sub.iter().map(|s| (*s).to_owned()).collect(),
        risk,
    };
    assert_eq!(
        p.classify_rules(),
        &[
            rule("acme-flash", &[], Risk::R2),
            rule("acme-tool", &["erase"], Risk::R2),
            rule("acme-probe", &[], Risk::R1),
        ]
    );
}

#[test]
fn profile_a_bad_classify_entry_rejects_the_whole_file() {
    let bad = [
        // R3 is never named by a profile.
        // R0 can never take effect, since an entry only raises: it is refused, not ignored.
        "[[classify]]\nrisk = \"R0\"\ncommands = [\"acme-flash\"]",
        "[[classify]]\nrisk = \"R3\"\ncommands = [\"acme-flash\"]",
        "[[classify]]\nrisk = \"U\"\ncommands = [\"acme-flash\"]",
        "[[classify]]\nrisk = \"R9\"\ncommands = [\"acme-flash\"]",
        "[[classify]]\ncommands = [\"acme-flash\"]",
        "[[classify]]\nrisk = \"R2\"",
        "[[classify]]\nrisk = \"R2\"\ncommands = []",
        "[[classify]]\nrisk = \"R2\"\ncommands = [\"  \"]",
        "[[classify]]\nrisk = \"R2\"\ncommands = [\"/usr/bin/acme-flash\"]",
        // The `flags_of` form of 4.6.1 has no counterpart in the policy rule.
        "[[classify]]\nrisk = \"R1\"\nflags_of = \"acme-tool\"\nflags = [\"--wipe\"]",
    ];
    for entry in bad {
        let result = Profile::parse(&with_classify(entry));
        assert!(result.is_err(), "must be refused: {entry}");
    }
    // The same file without the bad entry still loads.
    assert!(Profile::parse(&with_classify(TWO_ENTRIES)).is_ok());
}

#[test]
fn profile_classify_entries_raise_and_never_lower() {
    use serux_policy::classify_with;
    use serux_types::risk::Risk;
    let p = Profile::parse(&with_classify(&format!(
        // An R1 entry on a command the built-in table already makes R2 must not lower it.
        "{TWO_ENTRIES}\n[[classify]]\nrisk = \"R1\"\ncommands = [\"reboot\"]"
    )))
    .expect("loads");
    let rules = p.classify_rules();
    // (line, risk without the profile, risk with it)
    let table = [
        ("acme-flash --image x.bin", Risk::U, Risk::R2),
        ("acme-tool erase all", Risk::U, Risk::R2),
        ("acme-tool status", Risk::U, Risk::U),
        // U ranks above R1, so an R1 entry cannot pull an unknown command down.
        ("acme-probe", Risk::U, Risk::U),
        // The entry names `reboot` as R0; the built-in table keeps it higher.
        ("reboot", Risk::R2, Risk::R2),
        ("uname -a", Risk::R0, Risk::R0),
    ];
    for (line, before, after) in table {
        assert_eq!(classify_with(line, &[]).risk, before, "{line}");
        assert_eq!(classify_with(line, rules).risk, after, "{line}");
    }
}

#[test]
fn profile_with_no_entries_classifies_as_before() {
    use serux_policy::{classify, classify_with};
    for line in ["ls -l", "systemctl restart acme", "acme-flash", "rm -rf /"] {
        assert_eq!(
            classify_with(line, linux().classify_rules()),
            classify(line),
            "{line}"
        );
    }
}
