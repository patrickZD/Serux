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
