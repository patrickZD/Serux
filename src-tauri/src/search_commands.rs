//! Search service settings commands (T92, DESIGN.md 4.10.4). Wiring only: the
//! file rules live in `serux_store::search`, the key store in `CredentialVault`.
//!
//! A key crosses into the backend once, in `search_save`, and is written to the
//! credential store and wiped. Nothing here returns it: the window gets only "a
//! key is saved" (RL-03, RL-15).

use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_store::meta::CredentialRef;
use serux_store::search::{self, Kind, Provider, SearchConfig};
use serux_store::StoreError;
use serux_types::ids::SearchId;
use serux_types::secret::WriteBytes;
use serux_web::{Io, SearchQuery, WebError};

use crate::egress::mode_in;
use crate::endpoint_commands::KeyChange;
use crate::web_runtime::{service_for, SearchEgress, SearchKeys};

/// What "test connection" asks. Fixed: it carries nothing from any conversation.
pub const TEST_QUERY: &str = "serux connectivity test";

/// Error sent to the window: a code it translates, and a message that names a
/// setting but no path and no value.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchError {
    pub code: &'static str,
    pub message: String,
}

fn err(code: &'static str, message: impl Into<String>) -> SearchError {
    SearchError {
        code,
        message: message.into(),
    }
}

impl From<StoreError> for SearchError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::InvalidInput(why) => err("invalid", why),
            StoreError::NotFound(_) => err("notFound", "no such search service"),
            StoreError::Credential(_) => err(
                "credentialStore",
                "the system credential store could not be used",
            ),
            // The text of an I/O error carries file paths, so none of it is sent.
            _ => err("storage", "could not read or write the search settings"),
        }
    }
}

fn credential_error(e: CredentialError) -> SearchError {
    match e {
        CredentialError::NotPersistent => err(
            "notPersistent",
            "the system credential store cannot keep a key across restarts",
        ),
        _ => err(
            "credentialStore",
            "the system credential store could not be used",
        ),
    }
}

/// What the window sends to add or change a service. `id` is empty for a new one.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInput {
    pub id: Option<String>,
    pub name: String,
    pub kind: String,
    /// `searxng` only; ignored for the others, whose address is fixed.
    pub base_url: Option<String>,
    pub enabled: bool,
    pub key: KeyChange,
}

/// One service as the window sees it. `has_key` says a key is saved; there is no
/// field that could hold the key or the reference to it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub base_url: Option<String>,
    pub has_key: bool,
    pub enabled: bool,
}

impl ProviderView {
    fn of(p: &Provider) -> Self {
        Self {
            id: p.id.to_string(),
            name: p.name.clone(),
            kind: p.kind.as_str().to_owned(),
            base_url: p.base_url.clone(),
            has_key: p.key_ref.is_some(),
            enabled: p.enabled,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchList {
    pub providers: Vec<ProviderView>,
    pub allowed_domains: Vec<String>,
    pub allow_private_hosts: Vec<String>,
    /// `http://host:port` the web tools go through, if one is set.
    pub proxy: Option<String>,
    /// Why `search.toml` was not used, when it was not. The file is left as it is.
    pub problem: Option<String>,
}

/// The settings as they stand, or the reason the file cannot be used. Commands
/// that change the file go through this, so a hand-broken file is never replaced.
fn load_usable(home: &Path) -> Result<SearchConfig, SearchError> {
    let loaded = search::load(home)?;
    match loaded.problem {
        Some(why) => Err(err("fileProblem", why)),
        None => Ok(loaded.config),
    }
}

pub fn list_in(home: &Path) -> Result<SearchList, SearchError> {
    let loaded = search::load(home)?;
    let c = loaded.config;
    Ok(SearchList {
        providers: c.providers.iter().map(ProviderView::of).collect(),
        allowed_domains: c.allowed_domains,
        allow_private_hosts: c.allow_private_hosts,
        proxy: c.proxy,
        problem: loaded.problem,
    })
}

fn parse_id(text: &str) -> Result<SearchId, SearchError> {
    SearchId::new(text).map_err(|_| err("notFound", "no such search service"))
}

/// Builds the service the input describes. `previous` is the stored one when
/// editing.
fn build(
    input: &ProviderInput,
    id: SearchId,
    previous: Option<&Provider>,
) -> Result<Provider, SearchError> {
    let kind = Kind::parse(&input.kind)
        .ok_or_else(|| err("invalid", "kind has a value this version does not know"))?;
    let base_url = (kind == Kind::Searxng)
        .then(|| input.base_url.as_deref().map(str::trim))
        .flatten()
        .filter(|u| !u.is_empty())
        .map(str::to_owned);
    let reference = CredentialRef::search(&id);
    let key_ref = match input.key {
        KeyChange::Keep => previous.and_then(|p| p.key_ref.clone()),
        KeyChange::Set(_) => Some(reference),
        KeyChange::Remove => None,
    };
    Ok(Provider {
        id,
        name: input.name.trim().to_owned(),
        kind,
        base_url,
        key_ref,
        enabled: input.enabled,
    })
}

/// `vault` is `None` when the credential store could not be opened: then only a
/// save that leaves the key alone can succeed.
pub fn save_in(
    home: &Path,
    vault: Option<&CredentialVault>,
    input: ProviderInput,
) -> Result<ProviderView, SearchError> {
    let mut config = load_usable(home)?;
    let (id, previous) = match &input.id {
        Some(text) => {
            let id = parse_id(text)?;
            let previous = config.providers.iter().find(|p| p.id == id).cloned();
            if previous.is_none() {
                return Err(err("notFound", "no such search service"));
            }
            (id, previous)
        }
        None => (search::suggest_id(&input.name, &config.providers), None),
    };
    let provider = build(&input, id.clone(), previous.as_ref())?;
    let reference = CredentialRef::search(&id);
    // Check everything before the key store is touched: a refused save must not
    // leave a key behind.
    let mut next = config.clone();
    replace_or_push(&mut next, provider.clone());
    next.validate().map_err(|why| err("invalid", why))?;
    apply_key(vault, &reference, &input.key)?;
    replace_or_push(&mut config, provider.clone());
    if let Err(e) = search::save(home, &config) {
        if let (KeyChange::Set(_), None, Some(vault)) = (&input.key, &input.id, vault) {
            // A new service that could not be written must not leave its key.
            let _ = vault.delete(&reference);
        }
        return Err(e.into());
    }
    Ok(ProviderView::of(&provider))
}

fn replace_or_push(config: &mut SearchConfig, provider: Provider) {
    match config.providers.iter_mut().find(|p| p.id == provider.id) {
        Some(slot) => *slot = provider,
        None => config.providers.push(provider),
    }
}

fn apply_key(
    vault: Option<&CredentialVault>,
    reference: &CredentialRef,
    change: &KeyChange,
) -> Result<(), SearchError> {
    let unavailable = || {
        err(
            "credentialStore",
            "the system credential store could not be used",
        )
    };
    match change {
        KeyChange::Keep => Ok(()),
        KeyChange::Remove => vault
            .ok_or_else(unavailable)?
            .delete(reference)
            .map_err(credential_error),
        KeyChange::Set(text) => {
            // The copy handed to the store is wiped when it drops.
            let secret = WriteBytes::secret(text.clone().into_bytes());
            vault
                .ok_or_else(unavailable)?
                .save(reference, &secret)
                .map_err(credential_error)
        }
    }
}

pub fn delete_in(home: &Path, vault: &CredentialVault, id: &str) -> Result<(), SearchError> {
    load_usable(home)?;
    search::delete_provider(home, vault, &parse_id(id)?)?;
    Ok(())
}

pub fn set_enabled_in(home: &Path, id: &str, enabled: bool) -> Result<ProviderView, SearchError> {
    let mut config = load_usable(home)?;
    let id = parse_id(id)?;
    let slot = config
        .providers
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| err("notFound", "no such search service"))?;
    slot.enabled = enabled;
    let view = ProviderView::of(slot);
    search::save(home, &config)?;
    Ok(view)
}

/// `allowed_domains` as a whole. Spelling is tidied (trimmed, lower case, no
/// trailing dot); what is still not a bare domain is refused.
pub fn set_domains_in(home: &Path, domains: Vec<String>) -> Result<Vec<String>, SearchError> {
    let mut config = load_usable(home)?;
    config.allowed_domains = domains
        .iter()
        .map(|d| d.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|d| !d.is_empty())
        .collect();
    search::save(home, &config)?;
    Ok(config.allowed_domains)
}

/// `allow_private_hosts` as a whole, tidied the same way.
pub fn set_private_hosts_in(home: &Path, hosts: Vec<String>) -> Result<Vec<String>, SearchError> {
    let mut config = load_usable(home)?;
    config.allow_private_hosts = hosts
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    search::save(home, &config)?;
    Ok(config.allow_private_hosts)
}

/// The proxy of the web tools (ADR-0052). Empty text clears it; anything that is
/// not `http://host:port` is refused and the file is left as it was.
pub fn set_proxy_in(home: &Path, proxy: &str) -> Result<Option<String>, SearchError> {
    let mut config = load_usable(home)?;
    let proxy = proxy.trim();
    config.proxy = (!proxy.is_empty()).then(|| proxy.to_owned());
    search::save(home, &config)?;
    Ok(config.proxy)
}

/// How "test connection" went: a status word and how long it took. Never the
/// results, nor how many came back: the count told the person nothing (2026-11-25).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub status: &'static str,
    pub ms: u64,
}

fn status_of(e: WebError) -> &'static str {
    match e {
        WebError::EgressDenied => "notAllowed",
        WebError::Auth => "auth",
        WebError::RateLimited { .. } => "rateLimited",
        WebError::Timeout => "timeout",
        _ => "unreachable",
    }
}

/// One request with the fixed query, only because the person clicked (AC-120).
/// The service is asked even when it is switched off: the address is whitelisted
/// for this one request.
pub async fn test_in(
    home: &Path,
    vault: Option<CredentialVault>,
    id: &str,
) -> Result<TestResult, SearchError> {
    let config = load_usable(home)?;
    let id = parse_id(id)?;
    let mut provider = config
        .providers
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| err("notFound", "no such search service"))?;
    provider.enabled = true;
    let service =
        service_for(&provider, &config).map_err(|_| err("invalid", "the service settings"))?;
    // The proxy and the private hosts go with it: the request is made the way a
    // conversation would make it (ADR-0052 P8).
    let only = SearchConfig {
        providers: vec![provider],
        allow_private_hosts: config.allow_private_hosts.clone(),
        proxy: config.proxy.clone(),
        ..SearchConfig::default()
    };
    let egress = SearchEgress::new(mode_in(home), &only);
    let keys = SearchKeys::new(vault);
    let query = SearchQuery {
        query: TEST_QUERY.to_owned(),
        count: 3,
        recency: None,
        lang: None,
    };
    let began = Instant::now();
    let outcome = service
        .search(
            &Io {
                egress: &egress,
                keys: &keys,
            },
            &query,
        )
        .await;
    let ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(match outcome {
        Ok(_) => TestResult { status: "ok", ms },
        Err(e) => TestResult {
            status: status_of(e),
            ms,
        },
    })
}

fn home() -> Result<std::path::PathBuf, SearchError> {
    Ok(serux_store::home::serux_home()?)
}

fn os_vault() -> Result<CredentialVault, SearchError> {
    CredentialVault::os().map_err(credential_error)
}

#[tauri::command]
pub fn search_list() -> Result<SearchList, SearchError> {
    list_in(&home()?)
}

#[tauri::command]
pub fn search_save(input: ProviderInput) -> Result<ProviderView, SearchError> {
    // Only open the credential store when the key changes: listing and editing
    // other fields must work on a machine where it is locked.
    let vault = os_vault().ok();
    save_in(&home()?, vault.as_ref(), input)
}

#[tauri::command]
pub fn search_delete(id: String) -> Result<(), SearchError> {
    delete_in(&home()?, &os_vault()?, &id)
}

#[tauri::command]
pub fn search_set_enabled(id: String, enabled: bool) -> Result<ProviderView, SearchError> {
    set_enabled_in(&home()?, &id, enabled)
}

#[tauri::command]
pub fn search_set_domains(domains: Vec<String>) -> Result<Vec<String>, SearchError> {
    set_domains_in(&home()?, domains)
}

#[tauri::command]
pub fn search_set_private_hosts(hosts: Vec<String>) -> Result<Vec<String>, SearchError> {
    set_private_hosts_in(&home()?, hosts)
}

#[tauri::command]
pub fn search_set_proxy(proxy: String) -> Result<Option<String>, SearchError> {
    set_proxy_in(&home()?, &proxy)
}

#[tauri::command]
pub async fn search_test(id: String) -> Result<TestResult, SearchError> {
    test_in(&home()?, os_vault().ok(), &id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::testutil::{mock_vault, TempDir};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const CANARY: &str = "CANARY-search-key-5b7e";

    fn searxng(name: &str, url: &str) -> ProviderInput {
        ProviderInput {
            id: None,
            name: name.into(),
            kind: "searxng".into(),
            base_url: Some(url.into()),
            enabled: false,
            key: KeyChange::Keep,
        }
    }

    fn brave(name: &str, key: KeyChange) -> ProviderInput {
        ProviderInput {
            id: None,
            name: name.into(),
            kind: "brave".into(),
            base_url: None,
            enabled: true,
            key,
        }
    }

    fn file(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join("search.toml")).unwrap_or_default()
    }

    #[test]
    fn search_commands_a_hosted_service_cannot_be_saved_without_a_key() {
        let dir = TempDir::new();
        let vault = mock_vault();

        let refused = save_in(dir.path(), Some(&vault), brave("Brave", KeyChange::Keep));

        assert_eq!(refused.unwrap_err().code, "invalid");
        assert_eq!(file(&dir), "", "nothing was written");
    }

    #[test]
    fn search_commands_the_key_goes_to_the_vault_and_nowhere_else() {
        let dir = TempDir::new();
        let vault = mock_vault();

        let view = save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set(CANARY.into())),
        )
        .unwrap();

        assert_eq!(view.id, "brave");
        assert!(view.has_key && view.enabled);
        let reference = CredentialRef::parse("cred://search/brave").unwrap();
        assert!(vault.exists(&reference).unwrap());
        assert!(!file(&dir).contains(CANARY));
        assert!(file(&dir).contains("cred://search/brave"));
        let shown = serde_json::to_string(&view).unwrap()
            + &serde_json::to_string(&list_in(dir.path()).unwrap()).unwrap();
        assert!(
            !shown.contains(CANARY) && !shown.contains("cred://"),
            "{shown}"
        );
        assert!(!format!("{:?}", KeyChange::Set(CANARY.into())).contains(CANARY));
    }

    #[test]
    fn search_commands_editing_keeps_the_key_unless_it_is_replaced_or_removed() {
        let dir = TempDir::new();
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set(CANARY.into())),
        )
        .unwrap();
        let reference = CredentialRef::parse("cred://search/brave").unwrap();

        let mut edit = brave("Brave 2", KeyChange::Keep);
        edit.id = Some("brave".into());
        let view = save_in(dir.path(), Some(&vault), edit).unwrap();
        assert_eq!(view.name, "Brave 2");
        assert!(view.has_key && vault.exists(&reference).unwrap());

        // A hosted service needs its key, so removing it is refused and nothing changes.
        let mut remove = brave("Brave 2", KeyChange::Remove);
        remove.id = Some("brave".into());
        assert_eq!(
            save_in(dir.path(), Some(&vault), remove).unwrap_err().code,
            "invalid"
        );
        assert!(vault.exists(&reference).unwrap());
    }

    #[test]
    fn search_commands_a_self_hosted_service_needs_no_key_and_can_drop_one() {
        let dir = TempDir::new();
        let vault = mock_vault();
        let mut input = searxng("Lab", "https://lab.example.test");
        input.key = KeyChange::Set(CANARY.into());
        let view = save_in(dir.path(), Some(&vault), input).unwrap();
        assert!(view.has_key);

        let mut drop_key = searxng("Lab", "https://lab.example.test");
        drop_key.id = Some("lab".into());
        drop_key.key = KeyChange::Remove;
        let view = save_in(dir.path(), Some(&vault), drop_key).unwrap();

        assert!(!view.has_key);
        let reference = CredentialRef::parse("cred://search/lab").unwrap();
        assert!(
            !vault.exists(&reference).unwrap(),
            "the key is gone from the store too"
        );
    }

    #[test]
    fn search_commands_a_refused_save_leaves_no_key_behind() {
        let dir = TempDir::new();
        let vault = mock_vault();
        let mut bad = searxng("Lab", "http://lab.example.test");
        bad.key = KeyChange::Set(CANARY.into());

        let refused = save_in(dir.path(), Some(&vault), bad);

        assert_eq!(refused.unwrap_err().code, "invalid");
        let reference = CredentialRef::parse("cred://search/lab").unwrap();
        assert!(!vault.exists(&reference).unwrap());
        assert_eq!(file(&dir), "");
    }

    #[test]
    fn search_commands_a_key_cannot_be_set_when_the_credential_store_is_unavailable() {
        let dir = TempDir::new();
        let refused = save_in(
            dir.path(),
            None,
            brave("Brave", KeyChange::Set(CANARY.into())),
        );
        assert_eq!(refused.unwrap_err().code, "credentialStore");
        assert_eq!(file(&dir), "");
    }

    #[test]
    fn search_commands_two_services_with_one_name_get_two_ids() {
        let dir = TempDir::new();
        let vault = mock_vault();
        let first = save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set("k1".into())),
        )
        .unwrap();
        let second = save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set("k2".into())),
        )
        .unwrap();
        assert_eq!(
            (first.id.as_str(), second.id.as_str()),
            ("brave", "brave-2")
        );
    }

    #[test]
    fn search_commands_delete_removes_the_service_and_its_key() {
        let dir = TempDir::new();
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set(CANARY.into())),
        )
        .unwrap();

        delete_in(dir.path(), &vault, "brave").unwrap();

        assert!(list_in(dir.path()).unwrap().providers.is_empty());
        let reference = CredentialRef::parse("cred://search/brave").unwrap();
        assert!(!vault.exists(&reference).unwrap());
        assert_eq!(
            delete_in(dir.path(), &vault, "brave").unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn search_commands_enabling_and_disabling_changes_only_that_service() {
        let dir = TempDir::new();
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set("k".into())),
        )
        .unwrap();
        save_in(
            dir.path(),
            Some(&vault),
            searxng("Lab", "https://lab.example.test"),
        )
        .unwrap();

        assert!(!set_enabled_in(dir.path(), "brave", false).unwrap().enabled);

        let list = list_in(dir.path()).unwrap();
        assert_eq!(
            list.providers.iter().map(|p| p.enabled).collect::<Vec<_>>(),
            [false, false]
        );
        assert!(set_enabled_in(dir.path(), "lab", true).unwrap().enabled);
        assert_eq!(
            set_enabled_in(dir.path(), "zzz", true).unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn search_commands_domains_are_tidied_and_a_bad_one_changes_nothing() {
        let dir = TempDir::new();
        let ok = set_domains_in(dir.path(), vec![" Docs.Kernel.org. ".into(), "".into()]).unwrap();
        assert_eq!(ok, ["docs.kernel.org"]);

        for bad in [
            "https://docs.kernel.org",
            "docs.kernel.org/x",
            "*.kernel.org",
            "a b",
        ] {
            let refused = set_domains_in(dir.path(), vec![bad.into()]);
            assert_eq!(refused.unwrap_err().code, "invalid", "{bad}");
        }
        assert_eq!(
            list_in(dir.path()).unwrap().allowed_domains,
            ["docs.kernel.org"]
        );
    }

    #[test]
    fn search_commands_private_hosts_need_a_port() {
        let dir = TempDir::new();
        let ok = set_private_hosts_in(dir.path(), vec!["10.0.0.5:8080".into()]).unwrap();
        assert_eq!(ok, ["10.0.0.5:8080"]);
        let refused = set_private_hosts_in(dir.path(), vec!["10.0.0.5".into()]);
        assert_eq!(refused.unwrap_err().code, "invalid");
        assert_eq!(
            list_in(dir.path()).unwrap().allow_private_hosts,
            ["10.0.0.5:8080"]
        );
    }

    #[test]
    fn search_commands_a_broken_file_is_reported_and_never_rewritten() {
        let dir = TempDir::new();
        let broken = "schema_version = 1\nsurprise = 1\n";
        std::fs::write(dir.path().join("search.toml"), broken).unwrap();
        let vault = mock_vault();

        assert!(list_in(dir.path()).unwrap().problem.is_some());
        let results = [
            save_in(
                dir.path(),
                Some(&vault),
                brave("B", KeyChange::Set("k".into())),
            )
            .map(|_| ()),
            set_enabled_in(dir.path(), "x", true).map(|_| ()),
            set_domains_in(dir.path(), vec!["a.test".into()]).map(|_| ()),
            set_private_hosts_in(dir.path(), vec!["a.test:80".into()]).map(|_| ()),
            delete_in(dir.path(), &vault, "x"),
        ];
        for result in results {
            assert_eq!(result.unwrap_err().code, "fileProblem");
        }
        assert_eq!(file(&dir), broken);
    }

    // --- test connection ---

    /// A one-shot HTTP server on loopback. Remembers the request it got.
    fn serve(body: &'static str) -> (u16, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(String::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                *log.lock().unwrap() = String::from_utf8_lossy(&buf[..n]).into_owned();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        (port, seen)
    }

    fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    const ONE_HIT: &str = r#"{"results":[{"title":"T","url":"https://x.test/a","content":"c"}]}"#;

    #[test]
    fn search_commands_test_connection_sends_the_fixed_query_and_reports_only_the_status() {
        let dir = TempDir::new();
        let (port, seen) = serve(ONE_HIT);
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            searxng("Lab", &format!("http://127.0.0.1:{port}")),
        )
        .unwrap();

        // The service is switched off: the test still reaches it, once.
        let result = block_on(test_in(dir.path(), Some(vault), "lab")).unwrap();

        assert_eq!(result.status, "ok");
        let request = seen.lock().unwrap().clone();
        // Exactly the fixed words, nothing before or after them in the query.
        let line = request.lines().next().unwrap_or_default().to_owned();
        let query = line
            .split("q=")
            .nth(1)
            .and_then(|r| r.split(['&', ' ']).next());
        assert!(
            matches!(
                query,
                Some("serux+connectivity+test" | "serux%20connectivity%20test")
            ),
            "{line}"
        );
        assert!(
            !request.to_ascii_lowercase().contains("cookie"),
            "{request}"
        );
        let shown = serde_json::to_string(&result).unwrap();
        assert!(
            !shown.contains("x.test") && !shown.contains("\"T\""),
            "no result content: {shown}"
        );
    }

    #[test]
    fn search_commands_test_connection_names_what_went_wrong_without_detail() {
        let dir = TempDir::new();
        let closed = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            searxng("Lab", &format!("http://127.0.0.1:{closed}")),
        )
        .unwrap();

        let result = block_on(test_in(dir.path(), Some(vault.clone()), "lab")).unwrap();
        assert_eq!(result.status, "unreachable");

        let missing = block_on(test_in(dir.path(), Some(vault), "nope"));
        assert_eq!(missing.unwrap_err().code, "notFound");
    }

    #[test]
    fn search_commands_the_proxy_is_set_listed_cleared_and_a_bad_one_changes_nothing() {
        let dir = TempDir::new();
        assert_eq!(list_in(dir.path()).unwrap().proxy, None);

        let set = set_proxy_in(dir.path(), " http://127.0.0.1:7890 ").unwrap();
        assert_eq!(set.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(
            list_in(dir.path()).unwrap().proxy.as_deref(),
            Some("http://127.0.0.1:7890")
        );

        let before = file(&dir);
        for bad in ["socks5://127.0.0.1:1080", "127.0.0.1:7890", "http://h"] {
            assert_eq!(set_proxy_in(dir.path(), bad).unwrap_err().code, "invalid");
            assert_eq!(file(&dir), before, "{bad}");
        }

        assert_eq!(set_proxy_in(dir.path(), "").unwrap(), None);
        assert_eq!(list_in(dir.path()).unwrap().proxy, None);
        assert!(!file(&dir).contains("proxy"));
    }

    #[test]
    fn search_commands_test_connection_goes_through_the_proxy_with_the_name_as_given() {
        let dir = TempDir::new();
        let (port, seen) = serve("");
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set("k".into())),
        )
        .unwrap();
        set_proxy_in(dir.path(), &format!("http://127.0.0.1:{port}")).unwrap();

        // The one-shot proxy answers 200 and the tunnel then carries no TLS, so
        // the test fails; what matters is where it went.
        let result = block_on(test_in(dir.path(), Some(vault), "brave")).unwrap();

        // Slow machines may report a timeout here; only a success would be wrong.
        assert_ne!(result.status, "ok");
        let request = seen.lock().unwrap().clone();
        assert!(
            request.starts_with("CONNECT api.search.brave.com:443 HTTP/1.1"),
            "{request}"
        );
    }

    #[test]
    fn search_commands_test_connection_to_a_loopback_service_skips_the_proxy() {
        let dir = TempDir::new();
        let (proxy_port, proxy_seen) = serve("");
        let (port, seen) = serve(ONE_HIT);
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            searxng("Lab", &format!("http://127.0.0.1:{port}")),
        )
        .unwrap();
        set_proxy_in(dir.path(), &format!("http://127.0.0.1:{proxy_port}")).unwrap();

        let result = block_on(test_in(dir.path(), Some(vault), "lab")).unwrap();

        assert_eq!(result.status, "ok");
        assert!(!seen.lock().unwrap().is_empty());
        assert!(
            proxy_seen.lock().unwrap().is_empty(),
            "the proxy got nothing"
        );
    }

    #[test]
    fn search_commands_test_connection_obeys_the_network_mode() {
        let dir = TempDir::new();
        let vault = mock_vault();
        save_in(
            dir.path(),
            Some(&vault),
            brave("Brave", KeyChange::Set("k".into())),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("config.toml"),
            "schema_version = 1\n[network]\nenabled = \"disabled\"\n",
        )
        .unwrap();

        let result = block_on(test_in(dir.path(), Some(vault), "brave")).unwrap();

        assert_eq!(
            result.status, "notAllowed",
            "nothing leaves while the network is off"
        );
    }
}
