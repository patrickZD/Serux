//! The app side of the web tools (DESIGN.md 4.9.14, 4.10.4, 4.18.2, T91). Wiring
//! only: the rules live in `serux-agent` (the gate, the redaction, the limits),
//! `serux-web` (the requests) and `serux-network` (the egress check).
//!
//! What this file adds is what only the app knows: which services are enabled,
//! where their keys are, which domains are allowed, and where the events go.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::Value;
use serux_agent::ports::{Refusal, WebDecision};
use serux_agent::redact::web::WebRedactor;
use serux_agent::redact::{build_redactor, CustomMap, RedactorConfig};
use serux_agent::web::gate::Consent;
use serux_agent::web::{
    AuditFailed, BoxFuture, WebAudit, WebBackend, WebEnv, WebEventKind, WebSettings, WebTurn,
};
use serux_agent::Zeroizing;
use serux_network::{check_proxy, is_loopback_host, HostPort, Mode, Purpose, Target};
use serux_store::conversation_events;
use serux_store::credential::CredentialVault;
use serux_store::meta::CredentialRef;
use serux_store::search::{self, Kind, Provider, SearchConfig};
use serux_types::event::{Actor, EventType};
use serux_web::{
    Egress, FetchOptions, Fetched, Fetcher, Io, KeyProvider, KeyedConfig, Options, ProxyAddr,
    Resolver, SearchQuery, SearchResults, SearchService, SearxngConfig, SecretKey, SystemResolver,
    WebError,
};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::ai_commands::{Env, Preloaded};
use crate::audit_queue::{AuditEntry, AuditSink, NO_DEVICE};
use crate::egress::mode_in;

/// The egress policy for the search service: only the enabled services' own
/// addresses (DESIGN.md 4.18.2). Built from the file at the time of use, so a
/// service that was switched off is refused at once.
pub struct SearchEgress {
    mode: Mode,
    list: Vec<Target>,
}

impl SearchEgress {
    pub fn new(mode: Mode, config: &SearchConfig) -> Self {
        let list = config
            .enabled()
            .map(|p| {
                let (host, port) = p.target();
                Target::new(&host, port, Purpose::WebSearch)
            })
            .collect();
        Self { mode, list }
    }
}

impl Egress for SearchEgress {
    fn allows(&self, host: &str, port: u16) -> bool {
        let target = Target::new(host, port, Purpose::WebSearch);
        serux_network::check(self.mode, &self.list, &target).is_allowed()
    }

    fn allows_proxy(&self, host: &str, port: u16) -> bool {
        check_proxy(self.mode, host, port, Purpose::WebSearch).is_allowed()
    }
}

/// The egress policy for page reads: the allowed domains, and the ones the
/// person approved in this turn. Asked live, so an approval counts at once.
pub struct FetchEgress {
    mode: Mode,
    allowed: Vec<String>,
    turn: Arc<WebTurn>,
}

impl FetchEgress {
    pub fn new(mode: Mode, allowed: Vec<String>, turn: Arc<WebTurn>) -> Self {
        Self {
            mode,
            allowed,
            turn,
        }
    }
}

impl Egress for FetchEgress {
    fn allows(&self, host: &str, port: u16) -> bool {
        // A domain is approved as a name, so it is approved on whatever port the
        // address names; `check` still refuses port 0 and an empty host.
        let domains = self.allowed.iter().cloned().chain(self.turn.allowed_once());
        let list: Vec<Target> = domains
            .map(|d| Target::new(&d, port, Purpose::WebFetch))
            .collect();
        let target = Target::new(host, port, Purpose::WebFetch);
        serux_network::check(self.mode, &list, &target).is_allowed()
    }

    fn allows_proxy(&self, host: &str, port: u16) -> bool {
        check_proxy(self.mode, host, port, Purpose::WebFetch).is_allowed()
    }
}

/// Reads search service keys from the credential store, one request at a time. A
/// reference that does not name a search service is refused here, so no other
/// credential can reach a search request.
pub struct SearchKeys {
    vault: Option<CredentialVault>,
}

impl SearchKeys {
    pub fn new(vault: Option<CredentialVault>) -> Self {
        Self { vault }
    }
}

impl KeyProvider for SearchKeys {
    fn key(&self, key_ref: &str) -> Option<SecretKey> {
        let reference = CredentialRef::parse(key_ref).ok()?;
        reference.search_id()?;
        let bytes = self.vault.as_ref()?.load(&reference).ok()?;
        Some(SecretKey::new(bytes.as_slice().to_vec()))
    }
}

/// The service `web_search` uses, from its settings. A hosted service has a
/// fixed address and needs its key; `searxng` takes the address from the file.
/// With a proxy in `config`, the service goes through it unless it is on this
/// machine or at a `host:port` listed as private (ADR-0052 P3).
pub fn service_for(provider: &Provider, config: &SearchConfig) -> Result<SearchService, WebError> {
    let options = Options {
        proxy: proxy_for(provider, config)?,
        ..Options::default()
    };
    let key_ref = provider.key_ref.as_ref().map(ToString::to_string);
    match (provider.kind, key_ref) {
        (Kind::Searxng, key_ref) => SearchService::searxng_with(
            &SearxngConfig {
                base_url: provider.base_url.clone().unwrap_or_default(),
                key_ref,
            },
            &options,
        ),
        (Kind::Deepseek, Some(key_ref)) => {
            SearchService::deepseek_with(&KeyedConfig { key_ref }, &options)
        }
        (Kind::Brave, Some(key_ref)) => {
            SearchService::brave_with(&KeyedConfig { key_ref }, &options)
        }
        (_, None) => Err(WebError::BadConfig("the service needs a key")),
    }
}

fn proxy_for(provider: &Provider, config: &SearchConfig) -> Result<Option<ProxyAddr>, WebError> {
    let Some(raw) = &config.proxy else {
        return Ok(None);
    };
    let (host, port) = provider.target();
    let direct =
        is_loopback_host(&host) || private_hosts(config).contains(&HostPort::new(&host, port));
    if direct {
        return Ok(None);
    }
    ProxyAddr::parse(raw).map(Some)
}

/// `host:port` entries of `allow_private_hosts`, as the dialer wants them.
pub fn private_hosts(config: &SearchConfig) -> Vec<HostPort> {
    config
        .allow_private_hosts
        .iter()
        .filter_map(|entry| {
            let (host, port) = entry.rsplit_once(':')?;
            let host = host.trim_start_matches('[').trim_end_matches(']');
            Some(HostPort::new(host, port.parse().ok()?))
        })
        .collect()
}

/// How a page address is looked up. In a test, the names under `example.test`
/// (reserved, never real) go to this machine, so a page can be served from a
/// loopback listener and still be read through the same checks as any other.
#[cfg(not(test))]
fn resolver() -> Arc<dyn Resolver> {
    Arc::new(SystemResolver)
}

#[cfg(test)]
fn resolver() -> Arc<dyn Resolver> {
    struct Local;
    impl Resolver for Local {
        fn resolve(&self, host: &str, port: u16) -> Vec<std::net::IpAddr> {
            if host.trim_end_matches('.').ends_with(".example.test") {
                return vec![std::net::Ipv4Addr::LOCALHOST.into()];
            }
            SystemResolver.resolve(host, port)
        }
    }
    Arc::new(Local)
}

/// The requests of one turn: the search service, the page reader with its
/// per-turn cache, and the two egress policies.
pub struct AppWebBackend {
    search: SearchService,
    fetcher: Fetcher,
    search_egress: SearchEgress,
    fetch_egress: FetchEgress,
    keys: SearchKeys,
}

impl AppWebBackend {
    /// A proxy in `config` that cannot be read is an error, not a direct
    /// connection: nothing goes out that the person meant to send through it.
    pub fn new(
        search: SearchService,
        config: &SearchConfig,
        mode: Mode,
        turn: Arc<WebTurn>,
        keys: SearchKeys,
    ) -> Result<Self, WebError> {
        let proxy = config.proxy.as_deref().map(ProxyAddr::parse).transpose()?;
        let fetcher = Fetcher::new(
            mode,
            private_hosts(config),
            resolver(),
            FetchOptions::default(),
        )
        .with_proxy(proxy);
        Ok(Self {
            search,
            fetcher,
            search_egress: SearchEgress::new(mode, config),
            fetch_egress: FetchEgress::new(mode, config.allowed_domains.clone(), turn),
            keys,
        })
    }
}

impl WebBackend for AppWebBackend {
    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
    ) -> BoxFuture<'a, Result<SearchResults, WebError>> {
        Box::pin(async move {
            let io = Io {
                egress: &self.search_egress,
                keys: &self.keys,
            };
            self.search.search(&io, query).await
        })
    }

    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Fetched, WebError>> {
        Box::pin(async move {
            let io = Io {
                egress: &self.fetch_egress,
                keys: &self.keys,
            };
            self.fetcher.fetch(&io, url).await
        })
    }

    fn search_via_proxy(&self) -> bool {
        self.search.via_proxy()
    }

    fn fetch_via_proxy(&self, url: &str) -> bool {
        self.fetcher.via_proxy(url)
    }
}

/// Writes the web events into the open conversation's log (RL-10).
pub struct ConversationAudit {
    env: Arc<dyn Env>,
    device: String,
    origin: Option<&'static str>,
}

impl ConversationAudit {
    pub fn new(env: Arc<dyn Env>, device: String) -> Self {
        Self {
            env,
            device,
            origin: None,
        }
    }

    /// Mark every event as coming from `origin` (a `/aside` question).
    pub fn with_origin(mut self, origin: Option<&'static str>) -> Self {
        self.origin = origin;
        self
    }
}

impl WebAudit for ConversationAudit {
    fn record(&self, kind: WebEventKind, mut payload: Value) -> Result<(), AuditFailed> {
        if let (Some(origin), Some(map)) = (self.origin, payload.as_object_mut()) {
            map.insert("origin".to_owned(), Value::from(origin));
        }
        let event_type = match kind {
            WebEventKind::Consent => EventType::WebConsent,
            WebEventKind::Search => EventType::WebSearch,
            WebEventKind::Fetch => EventType::WebFetch,
        };
        let entry = AuditEntry {
            ts: OffsetDateTime::now_utc(),
            event_type,
            actor: Actor::Ai,
            payload,
        };
        AuditSink::append(self.env.conversation(), &self.device, entry).map_err(|_| AuditFailed)
    }
}

// ---- what a turn needs ---------------------------------------------------------

/// Whether a conversation that starts now offers the web tools: the file reads
/// and at least one service is enabled. A file that cannot be read means no.
pub fn web_tools_on(home: &Path) -> bool {
    match search::load(home) {
        Ok(loaded) => loaded.problem.is_none() && loaded.config.enabled().next().is_some(),
        Err(_) => false,
    }
}

/// Everything `build_web_env` takes from the turn.
pub struct WebInputs {
    pub env: Arc<dyn Env>,
    pub device: Option<String>,
    /// `Some("aside")` for a side question: its web events carry it (DESIGN.md 4.9.17 (f)).
    pub origin: Option<&'static str>,
    pub secrets: Vec<Zeroizing<String>>,
    pub config: RedactorConfig,
    pub map: Arc<CustomMap>,
    pub turn: Arc<WebTurn>,
    pub cancel: Arc<AtomicBool>,
}

/// Whether the person already agreed to use `provider`: on this device, or with
/// no device, in this conversation's own log (DESIGN.md 4.9.14).
fn consent_for(env: &dyn Env, device: Option<&str>, provider: &str) -> Consent {
    let granted = match device {
        Some(device) => env.catalog().device(device).is_ok_and(|d| {
            d.web_consent
                .iter()
                .any(|c| c.provider_id.as_str() == provider)
        }),
        None => env.conversation().active_dir().is_some_and(|dir| {
            conversation_events::granted_providers(&dir)
                .iter()
                .any(|p| p == provider)
        }),
    };
    if granted {
        Consent::Granted
    } else {
        Consent::NotAsked
    }
}

fn settings_of(
    config: &SearchConfig,
    provider: &Provider,
    consent: Consent,
    has_device: bool,
) -> WebSettings {
    WebSettings {
        provider_id: provider.id.to_string(),
        provider_name: provider.name.clone(),
        enabled_providers: config.enabled().map(|p| p.id.to_string()).collect(),
        allowed_domains: config.allowed_domains.clone(),
        consent,
        has_device,
    }
}

/// The environment of the web tools for one turn. A failure means no web tool
/// runs this turn: the call is answered as disabled (DESIGN.md 4.9.14).
pub fn build_web_env(i: WebInputs) -> Result<WebEnv, Refusal> {
    let home = i.env.home();
    let loaded = search::load(home).map_err(|_| Refusal::Unavailable)?;
    if loaded.problem.is_some() {
        return Err(Refusal::Unavailable);
    }
    let config = loaded.config;
    let provider = config
        .default_provider()
        .ok_or(Refusal::Unavailable)?
        .clone();
    let service = service_for(&provider, &config).map_err(|_| Refusal::Unavailable)?;
    let mode = mode_in(home);
    let keys = SearchKeys::new(i.env.vault().ok());
    let backend = AppWebBackend::new(service, &config, mode, i.turn.clone(), keys)
        .map_err(|_| Refusal::Unavailable)?;
    let consent = consent_for(&*i.env, i.device.as_deref(), provider.id.as_str());
    let settings = settings_of(&config, &provider, consent, i.device.is_some());
    // Two redactors built from the same values: the web tier for what goes out,
    // the ordinary one for what comes back.
    let source = Preloaded(i.secrets);
    let build = || build_redactor(&source, i.config.clone(), i.map.clone());
    let web = WebRedactor::new(build().map_err(|_| Refusal::Redaction)?, None);
    let seal = build().map_err(|_| Refusal::Redaction)?;
    let device = i.device.unwrap_or_else(|| NO_DEVICE.to_owned());
    let audit = ConversationAudit::new(i.env.clone(), device).with_origin(i.origin);
    let env = WebEnv::new(
        settings,
        Arc::new(backend),
        Arc::new(web),
        Arc::new(seal),
        i.turn,
        i.cancel,
    );
    Ok(env.with_audit(Arc::new(audit)))
}

/// Write down an answer the person gave: a consent goes on the device profile
/// (with no device the `web.consent` event is the record), an allowed domain
/// into `search.toml`. A failure only means it is not remembered.
pub fn remember(env: &dyn Env, device: Option<&str>, decision: WebDecision) -> Result<(), Refusal> {
    match decision {
        WebDecision::ConsentGranted { provider_id } => {
            let Some(device) = device else {
                return Ok(());
            };
            let at = OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .map_err(|_| Refusal::Unavailable)?;
            env.catalog()
                .record_web_consent(device, &provider_id, &at)
                .map(|_| ())
                .map_err(|_| Refusal::Unavailable)
        }
        WebDecision::DomainAdded { domain } => add_allowed_domain(env.home(), &domain),
    }
}

/// Add `domain` to `allowed_domains`. A file that cannot be read is left alone.
fn add_allowed_domain(home: &Path, domain: &str) -> Result<(), Refusal> {
    let loaded = search::load(home).map_err(|_| Refusal::Unavailable)?;
    if loaded.problem.is_some() {
        return Err(Refusal::Unavailable);
    }
    let mut config = loaded.config;
    if !config.allowed_domains.iter().any(|d| d == domain) {
        config.allowed_domains.push(domain.to_owned());
    }
    search::save(home, &config).map_err(|_| Refusal::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::search::SearchConfig;
    use serux_store::testutil::mock_vault;
    use serux_types::secret::WriteBytes;

    fn config() -> SearchConfig {
        let text = r#"
schema_version = 1
allowed_domains = ["docs.kernel.org"]
allow_private_hosts = ["10.0.0.5:8080", "[fd00::1]:80"]

[[provider]]
id = "brave"
name = "Brave"
kind = "brave"
key_ref = "cred://search/brave"
enabled = true

[[provider]]
id = "lab"
name = "Lab"
kind = "searxng"
base_url = "https://lab.example.test:8443"
enabled = false
"#;
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("serux-wr-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("search.toml"), text).unwrap();
        let loaded = search::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded.problem, None);
        loaded.config
    }

    #[test]
    fn web_wiring_the_search_egress_lists_only_enabled_services() {
        let c = config();
        let e = SearchEgress::new(Mode::Limited, &c);
        assert!(e.allows("api.search.brave.com", 443));
        assert!(!e.allows("api.search.brave.com", 8443), "the port counts");
        assert!(
            !e.allows("lab.example.test", 8443),
            "a disabled service is not listed"
        );
        assert!(
            !e.allows("docs.kernel.org", 443),
            "an allowed page domain is not a service"
        );
    }

    #[test]
    fn web_wiring_the_search_egress_follows_the_network_mode() {
        let c = config();
        assert!(!SearchEgress::new(Mode::Disabled, &c).allows("api.search.brave.com", 443));
        assert!(SearchEgress::new(Mode::Disabled, &c).allows("127.0.0.1", 8080));
        assert!(SearchEgress::new(Mode::Full, &c).allows("anywhere.example.test", 443));
    }

    #[test]
    fn web_wiring_the_fetch_egress_lists_allowed_domains_and_this_turns_answers() {
        let turn = Arc::new(WebTurn::default());
        let e = FetchEgress::new(Mode::Limited, vec!["docs.kernel.org".into()], turn.clone());
        assert!(e.allows("docs.kernel.org", 443));
        assert!(e.allows("DOCS.kernel.org.", 80), "spelling does not matter");
        assert!(!e.allows("docs.kernel.org", 0), "port 0 is no target");
        assert!(
            e.allows("docs.kernel.org", 8443),
            "the domain is what was approved, not a port"
        );
        assert!(!e.allows("elsewhere.example.test", 443));
        assert!(!e.allows("www.docs.kernel.org", 443), "no subdomains");

        turn.allow_once("elsewhere.example.test");
        assert!(
            e.allows("elsewhere.example.test", 443),
            "an answer counts at once"
        );
        turn.allow_added("added.example.test");
        assert!(e.allows("added.example.test", 443));
    }

    #[test]
    fn web_wiring_the_fetch_egress_reaches_loopback_only_when_the_network_is_off() {
        let turn = Arc::new(WebTurn::default());
        let e = FetchEgress::new(Mode::Disabled, vec!["docs.kernel.org".into()], turn);
        assert!(!e.allows("docs.kernel.org", 443));
        assert!(e.allows("127.0.0.1", 80));
    }

    #[test]
    fn web_wiring_only_a_search_key_can_be_read_through_the_search_keys() {
        let vault = mock_vault();
        for r in [
            "cred://search/brave",
            "cred://endpoint/main",
            "cred://thor-a/ssh-login",
        ] {
            let reference = CredentialRef::parse(r).unwrap();
            vault
                .save(&reference, &WriteBytes::secret(b"CANARY-key".to_vec()))
                .unwrap();
        }
        let keys = SearchKeys::new(Some(vault));

        let got = keys.key("cred://search/brave").unwrap();
        assert_eq!(got.expose(), b"CANARY-key");
        assert!(
            keys.key("cred://endpoint/main").is_none(),
            "a model key stays a model key"
        );
        assert!(
            keys.key("cred://thor-a/ssh-login").is_none(),
            "so does a device credential"
        );
        assert!(keys.key("not a reference").is_none());
        assert!(keys.key("cred://search/missing").is_none());
        assert!(SearchKeys::new(None).key("cred://search/brave").is_none());
    }

    #[test]
    fn web_wiring_private_hosts_are_read_as_host_and_port_and_a_bad_entry_is_skipped() {
        let mut c = config();
        // A hand-built config can hold what a file could not: it is skipped, not trusted.
        c.allow_private_hosts.push("no-port".into());
        c.allow_private_hosts.push("host:notaport".into());
        let hosts = private_hosts(&c);
        assert_eq!(
            hosts,
            [
                HostPort::new("10.0.0.5", 8080),
                HostPort::new("fd00::1", 80)
            ]
        );
    }

    #[test]
    fn web_wiring_a_service_is_made_from_its_settings_and_needs_its_key() {
        let c = config();
        assert!(service_for(&c.providers[0], &c).is_ok());
        assert!(service_for(&c.providers[1], &c).is_ok());
        let mut keyless = c.providers[0].clone();
        keyless.key_ref = None;
        assert!(service_for(&keyless, &c).is_err());
        assert_eq!(
            service_for(&c.providers[0], &c).unwrap().target().0,
            "api.search.brave.com"
        );
    }

    // --- the proxy (ADR-0052). Names start with `web_proxy_`. ---

    fn proxied() -> SearchConfig {
        let mut c = config();
        c.proxy = Some("http://127.0.0.1:7890".to_owned());
        c
    }

    fn backend(c: &SearchConfig, mode: Mode) -> AppWebBackend {
        let service = service_for(&c.providers[0], c).unwrap();
        let keys = SearchKeys::new(None);
        AppWebBackend::new(service, c, mode, Arc::new(WebTurn::default()), keys).unwrap()
    }

    #[test]
    fn web_proxy_a_hosted_service_goes_through_it_and_without_one_goes_direct() {
        let c = proxied();
        assert!(service_for(&c.providers[0], &c).unwrap().via_proxy());
        assert!(!service_for(&c.providers[0], &config()).unwrap().via_proxy());
    }

    #[test]
    fn web_proxy_a_loopback_or_listed_private_service_goes_direct() {
        let mut c = proxied();
        let mut local = c.providers[1].clone();
        local.base_url = Some("http://127.0.0.1:8080".to_owned());
        let mut lan = c.providers[1].clone();
        lan.base_url = Some("https://10.0.0.5:8080".to_owned());
        let mut other = c.providers[1].clone();
        other.base_url = Some("https://lab.example.test:8443".to_owned());
        c.providers
            .extend([local.clone(), lan.clone(), other.clone()]);

        assert!(!service_for(&local, &c).unwrap().via_proxy());
        assert!(!service_for(&lan, &c).unwrap().via_proxy());
        assert!(service_for(&other, &c).unwrap().via_proxy());
        // The same host on a port that was not listed is not exempt.
        lan.base_url = Some("https://10.0.0.5:9999".to_owned());
        assert!(service_for(&lan, &c).unwrap().via_proxy());
    }

    #[test]
    fn web_proxy_a_page_goes_through_it_except_loopback_and_listed_hosts() {
        let b = backend(&proxied(), Mode::Limited);
        assert!(b.fetch_via_proxy("https://docs.kernel.org/a"));
        assert!(!b.fetch_via_proxy("http://127.0.0.1:8000/a"));
        assert!(!b.fetch_via_proxy("http://localhost/a"));
        assert!(!b.fetch_via_proxy("http://10.0.0.5:8080/a"), "listed host");
        assert!(b.fetch_via_proxy("http://10.0.0.5:8081/a"));
        assert!(b.search_via_proxy());

        let direct = backend(&config(), Mode::Limited);
        assert!(!direct.fetch_via_proxy("https://docs.kernel.org/a"));
        assert!(!direct.search_via_proxy());
    }

    #[test]
    fn web_proxy_both_egress_policies_judge_the_proxy_by_the_network_mode() {
        let turn = Arc::new(WebTurn::default());
        for mode in [Mode::Limited, Mode::Full] {
            let c = proxied();
            assert!(SearchEgress::new(mode, &c).allows_proxy("proxy.corp.test", 3128));
            assert!(FetchEgress::new(mode, vec![], turn.clone()).allows_proxy("10.0.0.9", 3128));
        }
        let c = proxied();
        let search = SearchEgress::new(Mode::Disabled, &c);
        let fetch = FetchEgress::new(Mode::Disabled, vec![], turn);
        for e in [&search as &dyn Egress, &fetch] {
            assert!(e.allows_proxy("127.0.0.1", 7890));
            assert!(e.allows_proxy("localhost", 7890));
            assert!(!e.allows_proxy("proxy.corp.test", 3128));
            assert!(!e.allows_proxy("10.0.0.9", 3128));
        }
    }

    #[test]
    fn web_proxy_building_the_backend_does_not_connect_to_it() {
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let mut c = config();
        c.proxy = Some(format!(
            "http://127.0.0.1:{}",
            proxy.local_addr().unwrap().port()
        ));

        let b = backend(&c, Mode::Limited);
        assert!(b.search_via_proxy() && b.fetch_via_proxy("https://docs.kernel.org/a"));
        std::thread::sleep(std::time::Duration::from_millis(100));

        let accepted = proxy.accept();
        assert!(
            matches!(&accepted, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock),
            "the proxy was connected to: {accepted:?}"
        );
    }

    #[test]
    fn web_proxy_listing_the_proxy_does_not_open_it_as_a_target() {
        let c = proxied();
        assert!(!SearchEgress::new(Mode::Limited, &c).allows("127.0.0.1", 7890));
        let turn = Arc::new(WebTurn::default());
        assert!(!FetchEgress::new(Mode::Limited, vec![], turn).allows("127.0.0.1", 7890));
    }
}
