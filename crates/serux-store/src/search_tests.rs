use super::*;
use crate::device::{DeviceBook, DeviceInput};
use crate::testutil::{mock_vault, TempDir};
use serux_types::secret::WriteBytes;

const FULL: &str = r#"
schema_version = 1
default = "brave-main"
allowed_domains = ["docs.kernel.org", "www.rust-lang.org"]
allow_private_hosts = ["10.0.0.5:8080"]

[[provider]]
id = "brave-main"
name = "Brave"
kind = "brave"
key_ref = "cred://search/brave-main"
enabled = true

[[provider]]
id = "lab"
name = "Lab SearXNG"
kind = "searxng"
base_url = "http://10.0.0.5:8080"
enabled = false

[[provider]]
id = "ds"
name = "DeepSeek"
kind = "deepseek"
key_ref = "cred://search/ds"
"#;

fn write(dir: &TempDir, text: &str) {
    std::fs::write(dir.path().join(SEARCH_FILE), text).expect("write");
}

fn file_text(dir: &TempDir) -> String {
    std::fs::read_to_string(dir.path().join(SEARCH_FILE)).expect("read")
}

fn read(dir: &TempDir, text: &str) -> LoadedSearch {
    write(dir, text);
    load(dir.path()).expect("load never fails on content")
}

fn sid(text: &str) -> SearchId {
    SearchId::new(text).expect("id")
}

fn problem_of(text: &str) -> String {
    let dir = TempDir::new();
    let loaded = read(&dir, text);
    assert!(
        loaded.config.providers.is_empty(),
        "a refused file gives no services"
    );
    assert_eq!(file_text(&dir), text, "the file is left as it was");
    loaded.problem.expect("a problem is reported")
}

fn with_provider(extra: &str) -> String {
    format!("schema_version = 1\n\n[[provider]]\n{extra}\n")
}

fn provider_named(id: &str) -> Provider {
    Provider {
        id: sid(id),
        name: id.to_owned(),
        kind: Kind::Searxng,
        base_url: Some("https://s.test".to_owned()),
        key_ref: None,
        enabled: false,
    }
}

#[test]
fn a_new_id_comes_from_the_name_and_skips_reserved_words_and_ids_in_use() {
    let taken = [provider_named("brave"), provider_named("brave-2")];
    assert_eq!(suggest_id("Brave", &taken).as_str(), "brave-3");
    assert_eq!(suggest_id("Lab SearXNG", &taken).as_str(), "lab-searxng");
    assert_eq!(
        suggest_id("Search", &[]).as_str(),
        "search-2",
        "the word is reserved"
    );
    assert_eq!(
        suggest_id("内网搜索", &[]).as_str(),
        "search-service",
        "no ASCII letters at all"
    );
    let long = "x".repeat(60);
    assert!(suggest_id(&long, &[]).as_str().len() <= 32);
}

#[test]
fn a_missing_file_is_no_services_without_a_problem() {
    let dir = TempDir::new();
    let loaded = load(dir.path()).unwrap();
    assert_eq!(loaded.config, SearchConfig::default());
    assert_eq!(loaded.problem, None);
}

#[test]
fn a_full_file_reads_every_key() {
    let dir = TempDir::new();
    let loaded = read(&dir, FULL);
    assert_eq!(loaded.problem, None);
    let c = loaded.config;
    assert_eq!(c.default, Some(sid("brave-main")));
    assert_eq!(c.allowed_domains, ["docs.kernel.org", "www.rust-lang.org"]);
    assert_eq!(c.allow_private_hosts, ["10.0.0.5:8080"]);
    let [brave, lab, ds] = &c.providers[..] else {
        panic!("three services");
    };
    assert_eq!((brave.kind, brave.enabled), (Kind::Brave, true));
    assert_eq!(
        brave.key_ref.as_ref().map(ToString::to_string).as_deref(),
        Some("cred://search/brave-main")
    );
    assert_eq!(lab.base_url.as_deref(), Some("http://10.0.0.5:8080"));
    assert!(!lab.enabled && lab.key_ref.is_none());
    assert!(!ds.enabled, "enabled defaults to false");
}

#[test]
fn a_saved_config_reads_back_equal_and_names_the_schema_version() {
    let dir = TempDir::new();
    let config = read(&dir, FULL).config;
    let out = TempDir::new();
    save(out.path(), &config).unwrap();
    assert!(file_text(&out).contains("schema_version = 1"));
    assert_eq!(load(out.path()).unwrap().config, config);
    assert!(
        !out.path().join("search.toml.tmp").exists(),
        "no temporary file is left"
    );
}

#[test]
fn a_file_with_a_problem_gives_no_services_and_is_not_touched() {
    let cases = [
        ("not toml at all [", "parse"),
        ("default = \"x\"\n", "schema_version"),
        ("schema_version = 2\n", "newer"),
        ("schema_version = 1\nsurprise = 1\n", "surprise"),
        (&with_provider("id = \"a\"\nname = \"A\"\nkind = \"brave\"\nkey_ref = \"cred://search/a\"\nextra = 1"), "extra"),
        (&with_provider("id = \"a\"\nname = \"A\"\nkind = \"bing\""), "kind"),
        (&with_provider("id = \"search\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"https://s.test\""), "search"),
        (&with_provider("id = \"Up\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"https://s.test\""), "id"),
        (&with_provider("id = \"a\"\nname = \"\"\nkind = \"searxng\"\nbase_url = \"https://s.test\""), "name"),
        (&with_provider("id = \"a\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"https://s.test\"\nenabled = \"yes\""), "enabled"),
    ];
    for (text, needle) in cases {
        let why = problem_of(text);
        assert!(why.contains(needle), "{needle} not in {why}");
        assert!(why.starts_with(SEARCH_FILE), "{why}");
    }
}

#[test]
fn a_name_over_sixty_characters_is_refused() {
    let long = "n".repeat(61);
    let text = with_provider(&format!(
        "id = \"a\"\nname = \"{long}\"\nkind = \"searxng\"\nbase_url = \"https://s.test\""
    ));
    assert!(problem_of(&text).contains("name"));
}

#[test]
fn fields_that_do_not_fit_the_kind_are_refused() {
    let searxng_no_url = with_provider("id = \"a\"\nname = \"A\"\nkind = \"searxng\"");
    assert!(problem_of(&searxng_no_url).contains("base_url"));
    for kind in ["brave", "deepseek"] {
        let with_url = with_provider(&format!(
            "id = \"a\"\nname = \"A\"\nkind = \"{kind}\"\nbase_url = \"https://s.test\"\nkey_ref = \"cred://search/a\""
        ));
        assert!(problem_of(&with_url).contains("base_url"), "{kind}");
        let no_key = with_provider(&format!("id = \"a\"\nname = \"A\"\nkind = \"{kind}\""));
        assert!(problem_of(&no_key).contains("key_ref"), "{kind}");
    }
}

#[test]
fn a_key_reference_must_be_this_services_own() {
    for key_ref in ["cred://search/other", "cred://endpoint/a", "cred://thor/a"] {
        let text = with_provider(&format!(
            "id = \"a\"\nname = \"A\"\nkind = \"brave\"\nkey_ref = \"{key_ref}\""
        ));
        assert!(problem_of(&text).contains("key_ref"), "{key_ref}");
    }
}

#[test]
fn a_base_url_is_https_or_loopback_http_or_a_listed_private_host() {
    let url = |u: &str| {
        with_provider(&format!(
            "id = \"a\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"{u}\""
        ))
    };
    for bad in [
        "http://search.example.test",
        "http://10.0.0.9:8080",
        "ftp://s.test",
        "https://u:p@s.test",
        "https://s.test/?q=1",
        "https://s.test/#x",
        "s.test",
        "https://",
    ] {
        assert!(problem_of(&url(bad)).contains("base_url"), "{bad}");
    }
    let dir = TempDir::new();
    for good in [
        "https://s.test",
        "https://s.test:8443/searx",
        "http://127.0.0.1:8080",
        "http://localhost:8888",
    ] {
        assert_eq!(read(&dir, &url(good)).problem, None, "{good}");
    }
}

#[test]
fn http_to_a_private_host_needs_the_host_and_port_listed() {
    let provider = "[[provider]]\nid = \"a\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"http://10.0.0.5:8080\"\n";
    let dir = TempDir::new();
    let listed =
        format!("schema_version = 1\nallow_private_hosts = [\"10.0.0.5:8080\"]\n{provider}");
    assert_eq!(read(&dir, &listed).problem, None);
    let other_port =
        format!("schema_version = 1\nallow_private_hosts = [\"10.0.0.5:9090\"]\n{provider}");
    assert!(problem_of(&other_port).contains("base_url"));
}

#[test]
fn allowed_domains_are_lowercase_bare_names() {
    let domains = |d: &str| format!("schema_version = 1\nallowed_domains = [{d}]\n");
    for bad in [
        "\"Docs.Kernel.org\"",
        "\"docs.kernel.org:443\"",
        "\"docs.kernel.org/x\"",
        "\"*.kernel.org\"",
        "\"https://docs.kernel.org\"",
        "\"\"",
        "\" docs.kernel.org\"",
        "\"a..b\"",
        "\".kernel.org\"",
        "\"kernel.org.\"",
        "\"-a.org\"",
        "\"u@kernel.org\"",
        "\"docs.kernel.org\", \"docs.kernel.org\"",
    ] {
        assert!(
            problem_of(&domains(bad)).contains("allowed_domains"),
            "{bad}"
        );
    }
}

#[test]
fn private_hosts_are_lowercase_host_and_port() {
    let hosts = |h: &str| format!("schema_version = 1\nallow_private_hosts = [{h}]\n");
    for bad in [
        "\"10.0.0.5\"",
        "\"10.0.0.5:0\"",
        "\"10.0.0.5:99999\"",
        "\"Lab.Local:80\"",
        "\"http://10.0.0.5:80\"",
        "\"10.0.0.5:80/x\"",
        "\"*.lab:80\"",
        "\"10.0.0.5:80\", \"10.0.0.5:80\"",
    ] {
        assert!(
            problem_of(&hosts(bad)).contains("allow_private_hosts"),
            "{bad}"
        );
    }
    let dir = TempDir::new();
    let ok = hosts("\"10.0.0.5:80\", \"lab.local:8080\", \"[fd00::1]:80\"");
    assert_eq!(read(&dir, &ok).problem, None);
}

#[test]
fn the_default_must_name_a_service_and_ids_must_be_unique() {
    let provider = "[[provider]]\nid = \"a\"\nname = \"A\"\nkind = \"searxng\"\nbase_url = \"https://s.test\"\n";
    let bad_default = format!("schema_version = 1\ndefault = \"zzz\"\n{provider}");
    assert!(problem_of(&bad_default).contains("default"));
    let twice = format!("schema_version = 1\n{provider}\n{provider}");
    assert!(problem_of(&twice).contains("twice"));
}

#[test]
fn save_refuses_an_invalid_config_and_keeps_the_old_file() {
    let dir = TempDir::new();
    let mut config = read(&dir, FULL).config;
    let before = file_text(&dir);
    config.allowed_domains.push("Bad Domain".to_owned());
    assert!(matches!(
        save(dir.path(), &config),
        Err(StoreError::InvalidInput(_))
    ));
    assert_eq!(file_text(&dir), before);
}

#[test]
fn the_default_service_is_the_default_key_when_enabled_else_the_first_enabled() {
    let dir = TempDir::new();
    let mut config = read(&dir, FULL).config;
    assert_eq!(
        config.default_provider().map(|p| p.id.as_str()),
        Some("brave-main")
    );
    config.default = Some(sid("lab"));
    assert_eq!(
        config.default_provider().map(|p| p.id.as_str()),
        Some("brave-main"),
        "a disabled default is skipped"
    );
    config.default = None;
    assert_eq!(
        config.default_provider().map(|p| p.id.as_str()),
        Some("brave-main")
    );
    config.providers[0].enabled = false;
    assert!(config.default_provider().is_none());
    assert_eq!(config.enabled().count(), 0);
}

#[test]
fn a_service_names_the_host_and_port_the_egress_check_sees() {
    let dir = TempDir::new();
    let c = read(&dir, FULL).config;
    assert_eq!(
        c.providers[0].target(),
        ("api.search.brave.com".to_owned(), 443)
    );
    assert_eq!(c.providers[1].target(), ("10.0.0.5".to_owned(), 8080));
    assert_eq!(
        c.providers[2].target(),
        ("api.deepseek.com".to_owned(), 443)
    );
}

fn device_book_with_consent(home: &Path, providers: &[&str]) {
    let mut book = DeviceBook::default();
    let id = book
        .create(DeviceInput {
            name: "Thor A".to_owned(),
            ..DeviceInput::default()
        })
        .unwrap()
        .id
        .clone();
    for p in providers {
        book.record_web_consent(&id, &sid(p), "2026-11-24T08:00:00Z")
            .unwrap();
    }
    book.save(home).unwrap();
}

#[test]
fn deleting_a_service_removes_its_key_entry_default_and_consent() {
    let dir = TempDir::new();
    let mut config = read(&dir, FULL).config;
    config.providers[0].enabled = true;
    save(dir.path(), &config).unwrap();
    device_book_with_consent(dir.path(), &["brave-main", "ds"]);
    let vault = mock_vault();
    let key = CredentialRef::search(&sid("brave-main"));
    vault
        .save(&key, &WriteBytes::secret(b"CANARY-search-key".to_vec()))
        .unwrap();

    delete_provider(dir.path(), &vault, &sid("brave-main")).unwrap();

    let after = load(dir.path()).unwrap().config;
    assert!(after
        .providers
        .iter()
        .all(|p| p.id.as_str() != "brave-main"));
    assert_eq!(after.default, None, "a default that names it is cleared");
    assert!(!vault.exists(&key).unwrap());
    let devices = DeviceBook::load(dir.path()).unwrap();
    let kept: Vec<&str> = devices.list()[0]
        .web_consent
        .iter()
        .map(|c| c.provider_id.as_str())
        .collect();
    assert_eq!(kept, ["ds"], "only the deleted service's record goes");
}

#[test]
fn a_consent_cleanup_that_fails_does_not_fail_the_delete() {
    let dir = TempDir::new();
    read(&dir, FULL);
    std::fs::write(dir.path().join(crate::device::DEVICES_FILE), "{ not json").unwrap();
    delete_provider(dir.path(), &mock_vault(), &sid("ds")).unwrap();
    assert!(load(dir.path())
        .unwrap()
        .config
        .providers
        .iter()
        .all(|p| p.id.as_str() != "ds"));
}

#[test]
fn deleting_an_unknown_service_is_not_found_and_changes_nothing() {
    let dir = TempDir::new();
    read(&dir, FULL);
    let before = file_text(&dir);
    let result = delete_provider(dir.path(), &mock_vault(), &sid("nope"));
    assert!(matches!(result, Err(StoreError::NotFound(_))));
    assert_eq!(file_text(&dir), before);
}

#[test]
fn a_hand_broken_file_is_never_rewritten_by_a_delete() {
    let dir = TempDir::new();
    write(&dir, "schema_version = 1\nsurprise = 1\n");
    let result = delete_provider(dir.path(), &mock_vault(), &sid("ds"));
    assert!(matches!(result, Err(StoreError::InvalidDocument { .. })));
    assert_eq!(file_text(&dir), "schema_version = 1\nsurprise = 1\n");
}

#[test]
fn a_proxy_is_read_saved_and_named_for_the_egress_check() {
    let dir = TempDir::new();
    let text = "schema_version = 1\nproxy = \"http://127.0.0.1:7890\"\n";
    let config = read(&dir, text).config;
    assert_eq!(config.proxy.as_deref(), Some("http://127.0.0.1:7890"));
    assert_eq!(config.proxy_target(), Some(("127.0.0.1".to_owned(), 7890)));
    let out = TempDir::new();
    save(out.path(), &config).unwrap();
    assert!(file_text(&out).contains("proxy = \"http://127.0.0.1:7890\""));
    assert_eq!(load(out.path()).unwrap().config, config);
}

#[test]
fn an_empty_or_missing_proxy_means_direct_and_is_not_written() {
    let dir = TempDir::new();
    let empty = read(&dir, "schema_version = 1\nproxy = \"\"\n").config;
    assert_eq!(empty.proxy, None);
    assert_eq!(empty.proxy_target(), None);
    let out = TempDir::new();
    save(out.path(), &empty).unwrap();
    assert!(!file_text(&out).contains("proxy"));
    assert_eq!(read(&dir, FULL).config.proxy, None);
}

#[test]
fn a_proxy_that_is_not_http_host_port_makes_the_whole_file_unusable() {
    for proxy in [
        "https://127.0.0.1:7890",
        "socks5://127.0.0.1:1080",
        "127.0.0.1:7890",
        "http://127.0.0.1",
        "http://127.0.0.1:7890/",
        "http://user:pw@127.0.0.1:7890",
        "http://:7890",
        "http://127.0.0.1:7890?x=1",
    ] {
        let text = format!("schema_version = 1\nproxy = \"{proxy}\"\n");
        let why = problem_of(&text);
        assert!(why.contains("proxy"), "{proxy}: {why}");
    }
}

#[test]
fn a_save_with_a_bad_proxy_is_refused_and_keeps_the_old_file() {
    let dir = TempDir::new();
    write(&dir, FULL);
    let mut config = load(dir.path()).unwrap().config;
    config.proxy = Some("socks5://127.0.0.1:1080".to_owned());
    assert!(save(dir.path(), &config).is_err());
    assert_eq!(file_text(&dir), FULL);
}
