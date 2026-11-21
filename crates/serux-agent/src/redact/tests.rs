//! Table-driven tests: at least one positive and one negative case per category.

use super::*;

const CANARY: &str = "S3cr3t-Canary-9f3a";

fn secret(value: &str) -> Zeroizing<String> {
    Zeroizing::new(value.to_string())
}

fn plain() -> TextRedactor {
    TextRedactor::new(
        vec![secret(CANARY)],
        RedactorConfig::default(),
        CustomMap::new(),
    )
    .expect("default config is valid")
}

fn run(redactor: &TextRedactor, input: &str) -> String {
    redactor.redact(input).expect("redaction succeeds")
}

fn check(cases: &[(&str, &str)]) {
    let redactor = plain();
    for (input, expected) in cases {
        assert_eq!(&run(&redactor, input), expected, "input: {input:?}");
    }
}

#[test]
fn credential_exact_match() {
    let with = format!("login with {CANARY} ok");
    let twice = format!("x{CANARY}x and {CANARY}");
    check(&[
        (&with, "login with <REDACTED:credential> ok"),
        (&twice, "x<REDACTED:credential>x and <REDACTED:credential>"),
        ("nothing secret here", "nothing secret here"),
        ("S3cr3t-Canary", "S3cr3t-Canary"),
    ]);
}

#[test]
fn credential_shorter_than_four_bytes_is_not_matched() {
    let redactor = TextRedactor::new(
        vec![secret("abc"), secret("abcd")],
        RedactorConfig::default(),
        CustomMap::new(),
    )
    .expect("valid");
    assert_eq!(run(&redactor, "abc abcd"), "abc <REDACTED:credential>");
}

#[test]
fn private_key_blocks() {
    let cert = "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----";
    let public = "-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----";
    check(&[
        (
            "before\n-----BEGIN OPENSSH PRIVATE KEY-----\nb3Bl\nAAAA\n-----END OPENSSH PRIVATE KEY-----\nafter",
            "before\n<REDACTED:private_key>\nafter",
        ),
        (
            "-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----",
            "<REDACTED:private_key>",
        ),
        (
            "-----BEGIN PRIVATE KEY-----\nMIIE\n-----END PRIVATE KEY-----",
            "<REDACTED:private_key>",
        ),
        // Truncated output: everything after the header goes.
        (
            "x\n-----BEGIN RSA PRIVATE KEY-----\nMIIE",
            "x\n<REDACTED:private_key>",
        ),
        // Negatives: certificates and public keys are not secrets.
        (cert, cert),
        (public, public),
    ]);
}

#[test]
fn auth_headers() {
    check(&[
        (
            "Authorization: Bearer abc.def",
            "Authorization: <REDACTED:auth_header>",
        ),
        ("authorization: x", "authorization: <REDACTED:auth_header>"),
        (
            "> Cookie: sid=1; a=2\r\n",
            "> Cookie: <REDACTED:auth_header>\r\n",
        ),
        (
            "Set-Cookie: id=9; Path=/",
            "Set-Cookie: <REDACTED:auth_header>",
        ),
        (
            "Proxy-Authorization: Basic Zm9v\nHost: a",
            "Proxy-Authorization: <REDACTED:auth_header>\nHost: a",
        ),
        (
            "curl -H 'Authorization: Bearer xyz' https://h/x",
            "curl -H 'Authorization: <REDACTED:auth_header>' https://h/x",
        ),
        // Negatives.
        ("cookies: 3", "cookies: 3"),
        (
            "Authorization failed for user",
            "Authorization failed for user",
        ),
        ("Authorization:", "Authorization:"),
        ("Content-Type: text/plain", "Content-Type: text/plain"),
    ]);
}

#[test]
fn url_passwords() {
    check(&[
        (
            "http://user:pass@host:8080/p",
            "http://user:<REDACTED:url_password>@host:8080/p",
        ),
        (
            "git clone https://bob:p%40ss@git.example.com/r.git now",
            "git clone https://bob:<REDACTED:url_password>@git.example.com/r.git now",
        ),
        ("ftp://u:pa@ss@h/x", "ftp://u:<REDACTED:url_password>@h/x"),
        // Negatives.
        ("http://host:8080/x", "http://host:8080/x"),
        ("ssh://git@host/r", "ssh://git@host/r"),
        ("user@host:22", "user@host:22"),
        ("https://example.com/a@b", "https://example.com/a@b"),
        ("ssh://user:@host/", "ssh://user:@host/"),
    ]);
}

#[test]
fn sensitive_key_values() {
    check(&[
        ("password=hunter2", "password=<REDACTED:sensitive_key>"),
        (
            "DB_PASSWORD: s3cret value",
            "DB_PASSWORD: <REDACTED:sensitive_key>",
        ),
        (
            "export API_KEY=abc123",
            "export API_KEY=<REDACTED:sensitive_key>",
        ),
        (
            "{\"password\": \"hunter2\", \"user\": \"a\"}",
            "{\"password\": \"<REDACTED:sensitive_key>\", \"user\": \"a\"}",
        ),
        (
            "GET /x?token=abc&user=bob",
            "GET /x?token=<REDACTED:sensitive_key>&user=bob",
        ),
        ("wpa_psk = 12345678", "wpa_psk = <REDACTED:sensitive_key>"),
        ("access-key: AAA", "access-key: <REDACTED:sensitive_key>"),
        ("apikey=zzz", "apikey=<REDACTED:sensitive_key>"),
        // Negatives: no value, no separator, or an unrelated key.
        ("Enter password:", "Enter password:"),
        ("password for root", "password for root"),
        ("username=root", "username=root"),
        ("token://x", "token://x"),
    ]);
}

#[test]
fn known_token_formats() {
    check(&[
        (
            "key AKIAIOSFODNN7EXAMPLE end",
            "key <REDACTED:known_token> end",
        ),
        (
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "<REDACTED:known_token>",
        ),
        (
            "sk-ant-api03-abcdefghijklmnopqrstuvwx",
            "<REDACTED:known_token>",
        ),
        ("xoxb-123456789012-abcdefghij", "<REDACTED:known_token>"),
        (
            "tok eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.c2lnbmF0dXJl;",
            "tok <REDACTED:known_token>;",
        ),
        // Negatives: too short, mid-word, or no fixed prefix.
        ("AKIA1234", "AKIA1234"),
        (
            "task-abcdefghijklmnopqrstuvwxyz",
            "task-abcdefghijklmnopqrstuvwxyz",
        ),
        ("sk-short", "sk-short"),
        ("ghp_short", "ghp_short"),
    ]);
}

#[test]
fn ac18_network_and_device_identifiers_are_kept() {
    let kept = [
        "ping example.com",
        "inet 192.168.10.23/24 brd 192.168.10.255",
        "listening on :8080 and 0.0.0.0:22",
        "link/ether 02:42:ac:11:00:02 brd ff:ff:ff:ff:ff:ff",
        "SN: 2024A0B1C2D3 model THOR-X1 fw 1.2.3",
        "commit 3f786850e387550fdab836ed7e6dc881de23001b",
        "id 123e4567-e89b-12d3-a456-426614174000",
        "sha256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "at 0xffff88003f2a1000 in module",
        "https://example.com:8443/path?x=1",
    ];
    let redactor = plain();
    for text in kept {
        assert_eq!(run(&redactor, text), text);
    }
    assert_eq!(
        run(&redactor, "curl https://admin:pw1234@10.0.0.5:8443/api"),
        "curl https://admin:<REDACTED:url_password>@10.0.0.5:8443/api"
    );
}

fn with_words(words: &[&str], map: &Arc<CustomMap>) -> TextRedactor {
    let config = RedactorConfig {
        disabled: BTreeSet::new(),
        custom_words: words.iter().map(|w| w.to_string()).collect(),
    };
    TextRedactor::new(vec![], config, Arc::clone(map)).expect("valid")
}

#[test]
fn custom_words_get_session_consistent_placeholders() {
    let map = CustomMap::new();
    let redactor = with_words(&["Acme", "Project-X"], &map);
    assert_eq!(
        run(&redactor, "acme runs Project-X; ACME again"),
        "<CUSTOM_1> runs <CUSTOM_2>; <CUSTOM_1> again"
    );
    // A later turn with a fresh redactor but the same map keeps the numbers.
    let next = with_words(&["Project-X", "Acme"], &map);
    assert_eq!(
        run(&next, "Project-X then Acme"),
        "<CUSTOM_2> then <CUSTOM_1>"
    );
    assert_eq!(
        map.words(),
        vec!["acme".to_string(), "project-x".to_string()]
    );
    // Negative: no custom word present, nothing replaced.
    assert_eq!(run(&redactor, "plain text"), "plain text");
}

#[test]
fn custom_words_report_stats_and_ignore_blank_entries() {
    let map = CustomMap::new();
    let redactor = with_words(&["", "  ", "Acme"], &map);
    let (text, stats) = redactor
        .redact_with_stats("Acme and acme and x")
        .expect("ok");
    assert_eq!(text, "<CUSTOM_1> and <CUSTOM_1> and x");
    assert_eq!(stats.custom(), 2);
    assert_eq!(stats.total(), 2);
}

#[test]
fn stats_count_hits_per_category() {
    let redactor = plain();
    let input = format!("password=a1b2c3\n{CANARY}\nhttps://u:p@h/\nAuthorization: x");
    let (_, stats) = redactor.redact_with_stats(&input).expect("ok");
    assert_eq!(stats.count(Category::SensitiveKey), 1);
    assert_eq!(stats.count(Category::Credential), 1);
    assert_eq!(stats.count(Category::UrlPassword), 1);
    assert_eq!(stats.count(Category::AuthHeader), 1);
    assert_eq!(stats.count(Category::PrivateKey), 0);
    assert_eq!(stats.total(), 4);
}

#[test]
fn overlapping_matches_do_not_leak_or_double_replace() {
    // The credential sits inside a sensitive value: one placeholder, no leftovers.
    let redactor = plain();
    let out = run(&redactor, &format!("password={CANARY}-tail"));
    assert!(!out.contains("Canary"), "{out}");
    assert!(!out.contains("tail"), "{out}");
    assert_eq!(out.matches("<REDACTED:").count(), 1, "{out}");
}

#[test]
fn only_optional_categories_can_be_disabled() {
    for category in Category::ALL {
        let config = RedactorConfig {
            disabled: BTreeSet::from([category]),
            custom_words: vec![],
        };
        let built = TextRedactor::new(vec![], config, CustomMap::new());
        match category {
            Category::Credential | Category::PrivateKey => {
                assert_eq!(built.err(), Some(ConfigError(category)));
            }
            _ => assert!(built.is_ok(), "{category:?} should be switchable"),
        }
    }
}

#[test]
fn disabled_category_is_not_applied_but_others_are() {
    let config = RedactorConfig {
        disabled: BTreeSet::from([Category::SensitiveKey]),
        custom_words: vec![],
    };
    let redactor = TextRedactor::new(vec![], config, CustomMap::new()).expect("valid");
    assert_eq!(
        run(&redactor, "password=hunter2 https://u:p@h/"),
        "password=hunter2 https://u:<REDACTED:url_password>@h/"
    );
}

struct FakeSource(Result<Vec<&'static str>, &'static str>);

impl RedactorSource for FakeSource {
    fn load_secrets(&self) -> Result<Vec<Zeroizing<String>>, String> {
        match &self.0 {
            Ok(values) => Ok(values.iter().map(|v| secret(v)).collect()),
            Err(why) => Err((*why).to_string()),
        }
    }
}

#[test]
fn source_builds_a_redactor_from_vault_values() {
    let source = FakeSource(Ok(vec!["vault-value-1"]));
    let redactor =
        build_redactor(&source, RedactorConfig::default(), CustomMap::new()).expect("builds");
    assert_eq!(
        run(&redactor, "a vault-value-1 b"),
        "a <REDACTED:credential> b"
    );
}

#[test]
fn vault_read_failure_is_a_vault_error() {
    let source = FakeSource(Err("keyring locked"));
    let error = build_redactor(&source, RedactorConfig::default(), CustomMap::new())
        .expect_err("must fail");
    assert!(is_vault_error(&error));
    assert!(error.0.contains("keyring locked"));
    assert!(!is_vault_error(&RedactError("something else".into())));
}

#[test]
fn fault_switch_makes_redaction_fail() {
    let switch = FaultSwitch::new();
    let redactor = plain().with_fault(switch.clone());
    assert_eq!(run(&redactor, "ok"), "ok");
    switch.set(true);
    assert!(redactor.redact("ok").is_err());
    switch.set(false);
    assert_eq!(run(&redactor, "ok"), "ok");
}

#[test]
fn debug_output_shows_no_secret() {
    let rendered = format!("{:?}", plain());
    assert!(!rendered.contains("Canary"));
}
