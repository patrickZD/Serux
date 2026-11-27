//! Search services: `<SERUX_HOME>/search.toml` (DESIGN.md 4.10.4, ADR-0044, T90).
//!
//! The file holds a reference to each service's key (`cred://search/<id>`),
//! never the key itself (RL-03). Like `endpoints.toml`, a file that cannot be
//! read in full is refused as a whole and left as it is, so a typo cannot
//! quietly drop one service. It is separate from `endpoints.toml`: a broken
//! search file only turns web tools off.

use std::net::IpAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{is_reserved_id_word, SearchId};

use crate::credential::CredentialVault;
use crate::device::DeviceBook;
use crate::endpoints::{host_and_port, is_loopback_host};
use crate::meta::CredentialRef;
use crate::StoreError;

pub const SEARCH_FILE: &str = "search.toml";
const SCHEMA: u32 = 1;
const NAME_MAX_CHARS: usize = 60;
const DOMAIN_MAX_LEN: usize = 253;
const LABEL_MAX_LEN: usize = 63;

/// Which API a service speaks. Decides the request format and, for the hosted
/// kinds, the fixed address (DESIGN.md 4.10.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Searxng,
    Deepseek,
    Brave,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Searxng => "searxng",
            Kind::Deepseek => "deepseek",
            Kind::Brave => "brave",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Kind::Searxng, Kind::Deepseek, Kind::Brave]
            .into_iter()
            .find(|k| k.as_str() == text)
    }

    /// The fixed address of a hosted service, `None` for `searxng`.
    fn fixed_target(self) -> Option<(&'static str, u16)> {
        match self {
            Kind::Searxng => None,
            Kind::Deepseek => Some(("api.deepseek.com", 443)),
            Kind::Brave => Some(("api.search.brave.com", 443)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub id: SearchId,
    pub name: String,
    pub kind: Kind,
    /// `searxng` only.
    pub base_url: Option<String>,
    pub key_ref: Option<CredentialRef>,
    pub enabled: bool,
}

impl Provider {
    /// Host and port the egress check sees for this service. An IPv6 address is
    /// returned without brackets. The port defaults from the scheme.
    pub fn target(&self) -> (String, u16) {
        if let Some((host, port)) = self.kind.fixed_target() {
            return (host.to_owned(), port);
        }
        let url = self.base_url.as_deref().unwrap_or_default();
        let (scheme, rest) = url.split_once("://").unwrap_or(("https", ""));
        let authority = rest.split('/').next().unwrap_or("");
        let default_port = if scheme == "http" { 80 } else { 443 };
        let (host, port) = host_and_port(authority).unwrap_or((authority, None));
        (host.to_owned(), port.unwrap_or(default_port))
    }

    /// The rules that look at one service. `private_hosts` is the config's
    /// `allow_private_hosts`: a plain-http address off loopback needs its
    /// `host:port` listed there.
    fn validate(&self, private_hosts: &[String]) -> Result<(), String> {
        let name = self.name.trim().chars().count();
        if name == 0 || self.name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("name must be 1 to {NAME_MAX_CHARS} characters"));
        }
        match (self.kind, &self.base_url) {
            (Kind::Searxng, Some(url)) => check_base_url(url, private_hosts)?,
            (Kind::Searxng, None) => return Err("base_url is required for searxng".to_owned()),
            (_, Some(_)) => {
                return Err("base_url applies to searxng only; the address is fixed".to_owned())
            }
            (_, None) => {}
        }
        if self.kind != Kind::Searxng && self.key_ref.is_none() {
            return Err(format!("key_ref is required for {}", self.kind.as_str()));
        }
        match &self.key_ref {
            Some(r) if r.search_id() != Some(&self.id) => Err(format!(
                "key_ref must be cred://search/{} for this service",
                self.id
            )),
            _ => Ok(()),
        }
    }
}

/// An id for a new service, from its name. Reserved words and ids in use are
/// skipped with a numeric suffix; a name with no ASCII letters or digits gets
/// `search-service`.
pub fn suggest_id(name: &str, existing: &[Provider]) -> SearchId {
    let slug = crate::device::slugify(name);
    // `slugify` answers "device" for a name it cannot use, which is wrong here.
    let base = if slug == "device" {
        "search-service"
    } else {
        slug.as_str()
    };
    let id = crate::device::unique_slug(base, |candidate| {
        is_reserved_id_word(candidate) || existing.iter().any(|p| p.id.as_str() == candidate)
    });
    // `unique_slug` only returns slugs, and a reserved word is never returned.
    SearchId::new(&id).unwrap_or_else(|_| {
        SearchId::new("search-service").expect("search-service is a valid search id")
    })
}

/// The whole file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchConfig {
    pub default: Option<SearchId>,
    pub allowed_domains: Vec<String>,
    pub allow_private_hosts: Vec<String>,
    pub providers: Vec<Provider>,
    /// `http://host:port` CONNECT proxy for `web_search` and `web_fetch`
    /// (ADR-0052 P1). `None` means direct; an empty text in the file is `None`.
    pub proxy: Option<String>,
}

impl SearchConfig {
    /// Host and port of the proxy, which the egress check judges next to the
    /// target (ADR-0052 P4).
    pub fn proxy_target(&self) -> Option<(String, u16)> {
        crate::endpoints::proxy_host_port(self.proxy.as_deref()?)
    }

    pub fn enabled(&self) -> impl Iterator<Item = &Provider> {
        self.providers.iter().filter(|p| p.enabled)
    }

    /// The service `web_search` uses: `default` if it is enabled, otherwise the
    /// first enabled one, otherwise none.
    pub fn default_provider(&self) -> Option<&Provider> {
        self.default
            .as_ref()
            .and_then(|id| self.enabled().find(|p| &p.id == id))
            .or_else(|| self.enabled().next())
    }

    /// Unique ids, a `default` that names one of them, and the list rules.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(proxy) = &self.proxy {
            crate::endpoints::check_proxy(proxy)?;
        }
        check_list("allowed_domains", &self.allowed_domains, check_domain)?;
        check_list(
            "allow_private_hosts",
            &self.allow_private_hosts,
            check_private_host,
        )?;
        for (index, p) in self.providers.iter().enumerate() {
            p.validate(&self.allow_private_hosts)
                .map_err(|why| format!("service {:?}: {why}", p.id.as_str()))?;
            if self.providers[..index].iter().any(|q| q.id == p.id) {
                return Err(format!("id {:?} appears twice", p.id.as_str()));
            }
        }
        match &self.default {
            Some(id) if !self.providers.iter().any(|p| &p.id == id) => {
                Err(format!("default {:?} is not a service id", id.as_str()))
            }
            _ => Ok(()),
        }
    }
}

fn check_list(key: &str, items: &[String], check: fn(&str) -> bool) -> Result<(), String> {
    for (index, item) in items.iter().enumerate() {
        if !check(item) {
            return Err(format!("{key}: {item:?} is not accepted"));
        }
        if items[..index].contains(item) {
            return Err(format!("{key}: {item:?} appears twice"));
        }
    }
    Ok(())
}

/// A lowercase host name: dot-separated labels of `a-z0-9-`, no label empty or
/// starting or ending with `-`. No port, path, user info or wildcard.
fn check_domain(text: &str) -> bool {
    let label_ok = |l: &str| {
        (1..=LABEL_MAX_LEN).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    text.len() <= DOMAIN_MAX_LEN && text.split('.').all(label_ok)
}

/// `host:port` with a lowercase host name or an IP literal (`[v6]:port`).
fn check_private_host(text: &str) -> bool {
    match host_and_port(text) {
        Some((host, Some(_))) => {
            host.parse::<IpAddr>().is_ok() && text == text.to_ascii_lowercase()
                || check_domain(host)
        }
        _ => false,
    }
}

/// `https://`, or `http://` for loopback or a listed private `host:port`; no
/// query, fragment or user info.
fn check_base_url(raw: &str, private_hosts: &[String]) -> Result<(), String> {
    let bad = || {
        "base_url must be https://host, or http:// on loopback or a host:port in \
         allow_private_hosts, without ?, # or user info"
            .to_owned()
    };
    let (scheme, rest) = raw.split_once("://").ok_or_else(bad)?;
    if !matches!(scheme, "https" | "http") || rest.contains(['?', '#']) {
        return Err(bad());
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return Err(bad());
    }
    let (host, port) = host_and_port(authority).ok_or_else(bad)?;
    if host.is_empty() {
        return Err(bad());
    }
    if scheme == "http" && !is_loopback_host(host) {
        let listed = format!("{host}:{}", port.unwrap_or(80));
        if !private_hosts.iter().any(|h| h == &listed) {
            return Err(bad());
        }
    }
    Ok(())
}

/// What was read: the config in force, and why the file was not used, if so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSearch {
    pub config: SearchConfig,
    pub problem: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    schema_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    allowed_domains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    allow_private_hosts: Vec<String>,
    // Top-level keys come before the `[[provider]]` tables in the written file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proxy: Option<String>,
    #[serde(default, rename = "provider")]
    providers: Vec<RawProvider>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvider {
    id: String,
    name: String,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key_ref: Option<String>,
    #[serde(default)]
    enabled: bool,
}

impl From<&Provider> for RawProvider {
    fn from(p: &Provider) -> Self {
        Self {
            id: p.id.to_string(),
            name: p.name.clone(),
            kind: p.kind.as_str().to_owned(),
            base_url: p.base_url.clone(),
            key_ref: p.key_ref.as_ref().map(ToString::to_string),
            enabled: p.enabled,
        }
    }
}

impl TryFrom<RawProvider> for Provider {
    type Error = String;

    fn try_from(raw: RawProvider) -> Result<Self, String> {
        let id = SearchId::new(&raw.id).map_err(|e| format!("id {:?}: {e}", raw.id))?;
        let kind = Kind::parse(&raw.kind)
            .ok_or_else(|| "kind must be one of: searxng, deepseek, brave".to_owned())?;
        let key_ref = raw
            .key_ref
            .as_deref()
            .map(CredentialRef::parse)
            .transpose()
            .map_err(|_| "key_ref must look like cred://search/<id>".to_owned())?;
        Ok(Self {
            id,
            name: raw.name,
            kind,
            base_url: raw.base_url,
            key_ref,
            enabled: raw.enabled,
        })
    }
}

fn parse_file(text: &str) -> Result<SearchConfig, String> {
    let value: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    // The version is checked before the shape: a newer file may be laid out in
    // a way this code cannot read, and the useful reason is "too new".
    match value
        .get("schema_version")
        .and_then(toml::Value::as_integer)
    {
        Some(v) if v > i64::from(SCHEMA) => {
            return Err(format!(
                "schema_version {v} is newer than this Serux reads ({SCHEMA})"
            ));
        }
        Some(_) => {}
        None => return Err("schema_version is missing".to_owned()),
    }
    let raw: RawFile = value
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let config = SearchConfig {
        default: raw
            .default
            .as_deref()
            .map(SearchId::new)
            .transpose()
            .map_err(|e| format!("default: {e}"))?,
        allowed_domains: raw.allowed_domains,
        allow_private_hosts: raw.allow_private_hosts,
        proxy: raw.proxy.filter(|p| !p.is_empty()),
        providers: raw
            .providers
            .into_iter()
            .map(Provider::try_from)
            .collect::<Result<_, _>>()?,
    };
    config.validate()?;
    Ok(config)
}

/// Read `<home>/search.toml`. A missing file is no services. A file that cannot
/// be read in full gives no services and the reason, and is left untouched.
/// Only a read error that is not "not found" is an error.
pub fn load(home: &Path) -> Result<LoadedSearch, StoreError> {
    let text = match std::fs::read_to_string(home.join(SEARCH_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadedSearch {
                config: SearchConfig::default(),
                problem: None,
            })
        }
        Err(e) => return Err(e.into()),
    };
    Ok(match parse_file(&text) {
        Ok(config) => LoadedSearch {
            config,
            problem: None,
        },
        Err(why) => LoadedSearch {
            config: SearchConfig::default(),
            problem: Some(format!("{SEARCH_FILE}: {why}")),
        },
    })
}

/// Write the config after checking it: a temporary file, then a rename, so a
/// crash never leaves half a file.
pub fn save(home: &Path, config: &SearchConfig) -> Result<(), StoreError> {
    config.validate().map_err(StoreError::InvalidInput)?;
    let raw = RawFile {
        schema_version: Some(SCHEMA),
        default: config.default.as_ref().map(ToString::to_string),
        allowed_domains: config.allowed_domains.clone(),
        allow_private_hosts: config.allow_private_hosts.clone(),
        proxy: config.proxy.clone(),
        providers: config.providers.iter().map(RawProvider::from).collect(),
    };
    let text = toml::to_string_pretty(&raw).map_err(|e| StoreError::InvalidDocument {
        file: SEARCH_FILE.to_owned(),
        why: e.to_string(),
    })?;
    std::fs::create_dir_all(home)?;
    let tmp = home.join("search.toml.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, home.join(SEARCH_FILE)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Remove a service, its key and every device's confirmation for it. The key
/// goes first: if the credential store cannot delete it, nothing has changed.
/// A file the person broke by hand is never rewritten here. Clearing the
/// confirmations is best effort: a leftover record is only orphaned data.
pub fn delete_provider(
    home: &Path,
    vault: &CredentialVault,
    id: &SearchId,
) -> Result<(), StoreError> {
    let loaded = load(home)?;
    if let Some(why) = loaded.problem {
        return Err(StoreError::InvalidDocument {
            file: SEARCH_FILE.to_owned(),
            why,
        });
    }
    let mut config = loaded.config;
    let before = config.providers.len();
    config.providers.retain(|p| &p.id != id);
    if config.providers.len() == before {
        return Err(StoreError::NotFound(format!("search service {id}")));
    }
    vault
        .delete(&CredentialRef::search(id))
        .map_err(|e| StoreError::Credential(e.to_string()))?;
    if config.default.as_ref() == Some(id) {
        config.default = None;
    }
    save(home, &config)?;
    let _ = clear_consent(home, id);
    Ok(())
}

fn clear_consent(home: &Path, id: &SearchId) -> Result<(), StoreError> {
    let mut book = DeviceBook::load(home)?;
    if book.clear_web_consent_everywhere(id) > 0 {
        book.save(home)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
