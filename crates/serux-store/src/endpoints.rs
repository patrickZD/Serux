//! Model endpoints: `<SERUX_HOME>/endpoints.toml` (DESIGN.md 4.10.3, T51).
//!
//! The file holds a reference to each endpoint's key (`cred://endpoint/<id>`),
//! never the key itself (RL-03). A file that cannot be read in full is refused
//! as a whole and left as it is: a typo must not quietly drop one endpoint, and
//! a hand-edited file is replaced only by an explicit save.

use std::net::IpAddr;
use std::ops::RangeInclusive;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{is_reserved_id_word, EndpointId};

use crate::credential::CredentialVault;
use crate::meta::CredentialRef;
use crate::StoreError;

pub const ENDPOINTS_FILE: &str = "endpoints.toml";
const SCHEMA: u32 = 1;
const NAME_MAX_CHARS: usize = 60;
/// `context_tokens` of an OpenAI-compatible endpoint.
const CONTEXT_TOKENS: RangeInclusive<u32> = 1_000..=10_000_000;
/// `max_output_tokens` of either protocol: the most tokens one answer may have.
const MAX_OUTPUT_TOKENS: RangeInclusive<u32> = 256..=1_000_000;

macro_rules! text_enum {
    ($(#[$doc:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some($name::$variant),)+ _ => None }
            }

            fn choices() -> String {
                [$($text),+].join(", ")
            }
        }
    };
}

text_enum!(
    /// Wire protocol of the endpoint.
    Protocol { Anthropic => "anthropic", Openai => "openai" }
);
text_enum!(
    /// Where the endpoint runs; decides whether the first send asks (F-LLM-04).
    Location { Cloud => "cloud", Private => "private" }
);
text_enum!(
    /// Thinking depth, `anthropic` endpoints only.
    Effort { Low => "low", Medium => "medium", High => "high", Xhigh => "xhigh", Max => "max" }
);
text_enum!(
    /// Whether the endpoint calls tools. An `openai` endpoint starts `unknown`
    /// and is probed by "test connection" (F-LLM-03); `unknown` counts as `no`.
    ToolSupport { Unknown => "unknown", Yes => "yes", No => "no" }
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub id: EndpointId,
    pub name: String,
    pub protocol: Protocol,
    pub base_url: String,
    pub model: String,
    pub location: Location,
    pub key_ref: Option<CredentialRef>,
    pub effort: Option<Effort>,
    pub proxy: Option<String>,
    pub context_tokens: Option<u32>,
    /// The most tokens one answer may have. Absent: the protocol's default (DESIGN.md 4.10.3).
    pub max_output_tokens: Option<u32>,
    pub tools: ToolSupport,
    /// The model takes images (ADR-0063 I3). An optional key: absent is false.
    pub vision: bool,
}

impl Endpoint {
    /// Default `high`: `claude-opus-5-5` defaults to `medium` on its own, so the
    /// value must always be sent (DESIGN.md 4.10.3).
    pub fn effort_or_default(&self) -> Effort {
        self.effort.unwrap_or(Effort::High)
    }
}

impl Endpoint {
    /// Host and port a connection to this endpoint goes to, as the egress check
    /// sees them. An IPv6 address is returned without its brackets. The port
    /// defaults from the scheme (443 for https, 80 for http).
    pub fn target(&self) -> (String, u16) {
        let (scheme, rest) = self.base_url.split_once("://").unwrap_or(("https", ""));
        let authority = rest.split('/').next().unwrap_or("");
        let default_port = if scheme == "http" { 80 } else { 443 };
        let (host, port) = host_and_port(authority).unwrap_or((authority, None));
        (host.to_owned(), port.unwrap_or(default_port))
    }

    /// Host and port of the proxy, which is checked as well as the target.
    pub fn proxy_target(&self) -> Option<(String, u16)> {
        proxy_host_port(self.proxy.as_deref()?)
    }
}

/// Host and port of an `http://host:port` proxy address.
pub(crate) fn proxy_host_port(proxy: &str) -> Option<(String, u16)> {
    let rest = proxy.strip_prefix("http://")?;
    let (host, port) = host_and_port(rest)?;
    Some((host.to_owned(), port?))
}

/// An id for a new endpoint, from its name. Reserved words and ids in use are
/// skipped with a numeric suffix; a name with no ASCII letters or digits gets
/// `model`.
pub fn suggest_id(name: &str, existing: &[Endpoint]) -> EndpointId {
    let slug = crate::device::slugify(name);
    // `slugify` answers "device" for a name it cannot use, which is wrong here.
    let base = if slug == "device" {
        "model"
    } else {
        slug.as_str()
    };
    let id = crate::device::unique_slug(base, |candidate| {
        is_reserved_id_word(candidate) || existing.iter().any(|e| e.id.as_str() == candidate)
    });
    // `unique_slug` only returns slugs, and the reserved word is never returned.
    EndpointId::new(&id)
        .unwrap_or_else(|_| EndpointId::new("model").expect("model is a valid endpoint id"))
}

/// The whole list and the endpoint used when a device picks none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Endpoints {
    pub default: Option<EndpointId>,
    pub endpoints: Vec<Endpoint>,
}

/// What was read: the list in force, and why the file was not used, if so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedEndpoints {
    pub endpoints: Endpoints,
    pub problem: Option<String>,
}

/// The file as text. Every field a person can mistype is a plain string here,
/// so a refusal can name the key. Unknown keys are ignored, which includes the
/// removed `compat` and `fallbacks` (DESIGN.md 4.10.3): no `deny_unknown_fields`.
#[derive(Serialize, Deserialize)]
struct RawFile {
    schema_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(default, rename = "endpoint")]
    endpoints: Vec<RawEndpoint>,
}

#[derive(Serialize, Deserialize)]
struct RawEndpoint {
    id: String,
    name: String,
    protocol: String,
    base_url: String,
    model: String,
    location: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proxy: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tools: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    vision: bool,
}

impl From<&Endpoint> for RawEndpoint {
    fn from(e: &Endpoint) -> Self {
        Self {
            id: e.id.to_string(),
            name: e.name.clone(),
            protocol: e.protocol.as_str().to_owned(),
            base_url: e.base_url.clone(),
            model: e.model.clone(),
            location: e.location.as_str().to_owned(),
            key_ref: e.key_ref.as_ref().map(ToString::to_string),
            effort: e.effort.map(|v| v.as_str().to_owned()),
            proxy: e.proxy.clone(),
            context_tokens: e.context_tokens.map(i64::from),
            max_output_tokens: e.max_output_tokens.map(i64::from),
            tools: Some(e.tools.as_str().to_owned()),
            vision: e.vision,
        }
    }
}

/// One of the words an enum key accepts, or a reason that names the key.
fn choice<T>(
    key: &str,
    text: &str,
    parse: fn(&str) -> Option<T>,
    all: String,
) -> Result<T, String> {
    parse(text).ok_or_else(|| format!("{key} must be one of: {all}"))
}

impl TryFrom<RawEndpoint> for Endpoint {
    type Error = String;

    fn try_from(raw: RawEndpoint) -> Result<Self, String> {
        let id = EndpointId::new(&raw.id).map_err(|e| format!("id {:?}: {e}", raw.id))?;
        let protocol = choice(
            "protocol",
            &raw.protocol,
            Protocol::parse,
            Protocol::choices(),
        )?;
        let endpoint = Self {
            protocol,
            location: choice(
                "location",
                &raw.location,
                Location::parse,
                Location::choices(),
            )?,
            key_ref: raw
                .key_ref
                .as_deref()
                .map(CredentialRef::parse)
                .transpose()
                .map_err(|_| "key_ref must look like cred://endpoint/<id>".to_owned())?,
            effort: opt_choice(
                "effort",
                raw.effort.as_deref(),
                Effort::parse,
                Effort::choices(),
            )?,
            tools: match raw.tools.as_deref() {
                Some(text) => choice("tools", text, ToolSupport::parse, ToolSupport::choices())?,
                None if protocol == Protocol::Anthropic => ToolSupport::Yes,
                None => ToolSupport::Unknown,
            },
            context_tokens: raw.context_tokens.map(context_tokens).transpose()?,
            max_output_tokens: raw.max_output_tokens.map(max_output_tokens).transpose()?,
            vision: raw.vision,
            id,
            name: raw.name,
            base_url: raw.base_url,
            model: raw.model,
            proxy: raw.proxy,
        };
        endpoint.validate()?;
        Ok(endpoint)
    }
}

fn opt_choice<T>(
    key: &str,
    text: Option<&str>,
    parse: fn(&str) -> Option<T>,
    all: String,
) -> Result<Option<T>, String> {
    text.map(|t| choice(key, t, parse, all)).transpose()
}

fn context_tokens(value: i64) -> Result<u32, String> {
    u32::try_from(value)
        .ok()
        .filter(|v| CONTEXT_TOKENS.contains(v))
        .ok_or_else(|| {
            format!(
                "context_tokens must be {} to {}",
                CONTEXT_TOKENS.start(),
                CONTEXT_TOKENS.end()
            )
        })
}

fn max_output_tokens(value: i64) -> Result<u32, String> {
    u32::try_from(value)
        .ok()
        .filter(|v| MAX_OUTPUT_TOKENS.contains(v))
        .ok_or_else(|| {
            format!(
                "max_output_tokens must be {} to {}",
                MAX_OUTPUT_TOKENS.start(),
                MAX_OUTPUT_TOKENS.end()
            )
        })
}

impl Endpoint {
    /// The rules of DESIGN.md 4.10.3 that look at one endpoint. Every reason
    /// starts with the key it is about.
    pub fn validate(&self) -> Result<(), String> {
        let name_len = self.name.trim().chars().count();
        if name_len == 0 || self.name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("name must be 1 to {NAME_MAX_CHARS} characters"));
        }
        if self.model.trim().is_empty() {
            return Err("model must not be empty".to_owned());
        }
        check_base_url(&self.base_url)?;
        if let Some(proxy) = &self.proxy {
            check_proxy(proxy)?;
        }
        if let Some(key_ref) = &self.key_ref {
            if key_ref.endpoint_id() != Some(&self.id) {
                return Err(format!(
                    "key_ref must be cred://endpoint/{} for this endpoint",
                    self.id
                ));
            }
        }
        self.check_protocol_fields()
    }

    /// `context_tokens` means something to `openai` only. A value on the wrong
    /// side would have no reader, so it is refused instead of silently ignored.
    /// `effort` is accepted on both protocols (DESIGN.md 4.10.2, 4.10.3).
    fn check_protocol_fields(&self) -> Result<(), String> {
        if self.protocol == Protocol::Anthropic && self.context_tokens.is_some() {
            return Err("context_tokens applies to openai endpoints only".to_owned());
        }
        Ok(())
    }
}

impl Endpoints {
    /// Unique ids, and a `default` that names one of them.
    pub fn validate(&self) -> Result<(), String> {
        for (index, endpoint) in self.endpoints.iter().enumerate() {
            endpoint
                .validate()
                .map_err(|why| format!("endpoint {:?}: {why}", endpoint.id.as_str()))?;
            if self.endpoints[..index].iter().any(|e| e.id == endpoint.id) {
                return Err(format!("id {:?} appears twice", endpoint.id.as_str()));
            }
        }
        match &self.default {
            Some(id) if !self.endpoints.iter().any(|e| &e.id == id) => {
                Err(format!("default {:?} is not an endpoint id", id.as_str()))
            }
            _ => Ok(()),
        }
    }
}

/// Splits `host`, `host:port` and `[v6]:port`. `None` for a malformed port.
pub(crate) fn host_and_port(authority: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (inner, after) = rest.split_once(']')?;
        (inner, after.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let port = match port {
        None => None,
        Some(text) => Some(text.parse::<u16>().ok().filter(|p| *p != 0)?),
    };
    Some((host, port))
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// `https://`, or `http://` for a loopback host; no query, fragment or user info.
fn check_base_url(raw: &str) -> Result<(), String> {
    let bad = || {
        "base_url must be https://host, or http:// on loopback, without ?, # or user info"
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
    let (host, _) = host_and_port(authority).ok_or_else(bad)?;
    if host.is_empty() || (scheme == "http" && !is_loopback_host(host)) {
        return Err(bad());
    }
    Ok(())
}

/// `http://host:port` and nothing else: a CONNECT proxy without authentication.
pub(crate) fn check_proxy(raw: &str) -> Result<(), String> {
    let bad = || "proxy must look like http://host:port, with no path or user info".to_owned();
    let rest = raw.strip_prefix("http://").ok_or_else(bad)?;
    if rest.contains(['/', '?', '#', '@']) {
        return Err(bad());
    }
    match host_and_port(rest) {
        Some((host, Some(_))) if !host.is_empty() => Ok(()),
        _ => Err(bad()),
    }
}

fn parse_file(text: &str) -> Result<Endpoints, String> {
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
    let default = raw
        .default
        .as_deref()
        .map(EndpointId::new)
        .transpose()
        .map_err(|e| format!("default: {e}"))?;
    let endpoints = raw
        .endpoints
        .into_iter()
        .map(Endpoint::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let all = Endpoints { default, endpoints };
    all.validate()?;
    Ok(all)
}

/// Read `<home>/endpoints.toml`. A missing file is an empty list. A file that
/// cannot be read in full gives an empty list and the reason, and is left
/// untouched. Only a read error that is not "not found" is an error.
pub fn load(home: &Path) -> Result<LoadedEndpoints, StoreError> {
    let empty = |problem| LoadedEndpoints {
        endpoints: Endpoints::default(),
        problem,
    };
    let text = match std::fs::read_to_string(home.join(ENDPOINTS_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(empty(None)),
        Err(e) => return Err(e.into()),
    };
    Ok(match parse_file(&text) {
        Ok(endpoints) => LoadedEndpoints {
            endpoints,
            problem: None,
        },
        Err(why) => empty(Some(format!("{ENDPOINTS_FILE}: {why}"))),
    })
}

/// Write the list after checking it: a temporary file, then a rename, so a crash
/// never leaves half a file.
pub fn save(home: &Path, endpoints: &Endpoints) -> Result<(), StoreError> {
    endpoints.validate().map_err(StoreError::InvalidInput)?;
    let raw = RawFile {
        schema_version: Some(SCHEMA),
        default: endpoints.default.as_ref().map(ToString::to_string),
        endpoints: endpoints.endpoints.iter().map(RawEndpoint::from).collect(),
    };
    let text = toml::to_string_pretty(&raw).map_err(|e| StoreError::InvalidDocument {
        file: ENDPOINTS_FILE.to_owned(),
        why: e.to_string(),
    })?;
    std::fs::create_dir_all(home)?;
    let path = home.join(ENDPOINTS_FILE);
    let tmp = home.join("endpoints.toml.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Remove an endpoint and its key. The key goes first: if the credential store
/// cannot delete it, nothing has changed and the error says so, rather than
/// leaving a key behind that no endpoint names. A file the person broke by hand
/// is never rewritten here.
pub fn delete_endpoint(
    home: &Path,
    vault: &CredentialVault,
    id: &EndpointId,
) -> Result<(), StoreError> {
    let loaded = load(home)?;
    if let Some(why) = loaded.problem {
        return Err(StoreError::InvalidDocument {
            file: ENDPOINTS_FILE.to_owned(),
            why,
        });
    }
    let mut all = loaded.endpoints;
    let before = all.endpoints.len();
    all.endpoints.retain(|e| &e.id != id);
    if all.endpoints.len() == before {
        return Err(StoreError::NotFound(format!("endpoint {id}")));
    }
    vault
        .delete(&CredentialRef::endpoint(id))
        .map_err(|e| StoreError::Credential(e.to_string()))?;
    if all.default.as_ref() == Some(id) {
        all.default = None;
    }
    save(home, &all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{mock_vault, TempDir};
    use serux_types::secret::WriteBytes;

    const CANARY: &[u8] = b"CANARY-endpoint-key-9c2e";

    const ANTHROPIC: &str = r#"
schema_version = 1
default = "main"

[[endpoint]]
id = "main"
name = "Anthropic"
protocol = "anthropic"
base_url = "https://api.anthropic.com"
model = "claude-opus-5-5"
location = "cloud"
key_ref = "cred://endpoint/main"
effort = "xhigh"
"#;

    const OPENAI: &str = r#"
schema_version = 1

[[endpoint]]
id = "lab"
name = "Lab vLLM"
protocol = "openai"
base_url = "http://127.0.0.1:8000/v1"
model = "qwen3"
location = "private"
context_tokens = 32768
tools = "yes"
proxy = "http://127.0.0.1:3128"
"#;

    fn write(dir: &TempDir, text: &str) {
        std::fs::write(dir.path().join(ENDPOINTS_FILE), text).expect("write");
    }

    fn file_text(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join(ENDPOINTS_FILE)).expect("read")
    }

    fn doc(dir: &TempDir, text: &str) -> LoadedEndpoints {
        write(dir, text);
        load(dir.path()).expect("load never fails on content")
    }

    #[test]
    fn vision_is_off_when_the_key_is_absent_and_round_trips_when_set() {
        let dir = TempDir::new();
        let old = doc(&dir, ANTHROPIC);
        assert!(old.problem.is_none());
        assert!(!old.endpoints.endpoints[0].vision);
        let on = ANTHROPIC.replace(
            "effort = \"xhigh\"",
            "effort = \"xhigh\"
vision = true",
        );
        let mut loaded = doc(&dir, &on);
        assert!(loaded.endpoints.endpoints[0].vision);
        save(dir.path(), &loaded.endpoints).expect("save");
        assert!(file_text(&dir).contains("vision = true"));
        loaded = load(dir.path()).expect("load");
        assert!(loaded.endpoints.endpoints[0].vision);
        loaded.endpoints.endpoints[0].vision = false;
        save(dir.path(), &loaded.endpoints).expect("save");
        assert!(!file_text(&dir).contains("vision"), "false is not written");
    }

    #[test]
    fn max_output_tokens_is_absent_by_default_and_round_trips_on_either_protocol() {
        for base in [ANTHROPIC, OPENAI] {
            let dir = TempDir::new();
            let old = doc(&dir, base);
            assert!(old.problem.is_none());
            assert_eq!(old.endpoints.endpoints[0].max_output_tokens, None);
            assert!(!file_text(&dir).contains("max_output_tokens"));

            let set = format!(
                "{base}max_output_tokens = 32000
"
            );
            let mut loaded = doc(&dir, &set);
            assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
            assert_eq!(loaded.endpoints.endpoints[0].max_output_tokens, Some(32000));
            save(dir.path(), &loaded.endpoints).expect("save");
            assert!(file_text(&dir).contains("max_output_tokens = 32000"));

            loaded.endpoints.endpoints[0].max_output_tokens = None;
            save(dir.path(), &loaded.endpoints).expect("save");
            assert!(
                !file_text(&dir).contains("max_output_tokens"),
                "absent is not written"
            );
        }
    }

    #[test]
    fn max_output_tokens_outside_its_range_refuses_the_file_and_names_the_key() {
        for bad in ["0", "255", "1000001", "-5"] {
            let dir = TempDir::new();
            let why = doc(
                &dir,
                &format!(
                    "{ANTHROPIC}max_output_tokens = {bad}
"
                ),
            )
            .problem
            .unwrap_or_default();
            assert!(why.contains("max_output_tokens"), "{bad}: {why}");
        }
    }

    #[test]
    fn a_missing_file_is_an_empty_list_without_a_problem() {
        let dir = TempDir::new();
        let loaded = load(dir.path()).unwrap();
        assert!(loaded.endpoints.endpoints.is_empty());
        assert_eq!(loaded.problem, None);
    }

    #[test]
    fn an_anthropic_endpoint_reads_every_field() {
        let dir = TempDir::new();
        let loaded = doc(&dir, ANTHROPIC);
        assert_eq!(loaded.problem, None);
        let e = &loaded.endpoints.endpoints[0];
        assert_eq!(e.id.as_str(), "main");
        assert_eq!(e.protocol, Protocol::Anthropic);
        assert_eq!(e.location, Location::Cloud);
        assert_eq!(
            e.key_ref.as_ref().map(|r| r.to_string()).as_deref(),
            Some("cred://endpoint/main")
        );
        assert_eq!(e.effort, Some(Effort::Xhigh));
        assert_eq!(
            loaded.endpoints.default.as_ref().map(|d| d.as_str()),
            Some("main")
        );
    }

    #[test]
    fn defaults_apply_when_optional_keys_are_absent() {
        let dir = TempDir::new();
        let text = ANTHROPIC.replace("effort = \"xhigh\"\n", "");
        let e = doc(&dir, &text).endpoints.endpoints.remove(0);
        assert_eq!(e.effort_or_default(), Effort::High);
        assert_eq!(
            e.tools,
            ToolSupport::Yes,
            "an anthropic endpoint is not probed"
        );
        let o = doc(&dir, &OPENAI.replace("tools = \"yes\"\n", ""))
            .endpoints
            .endpoints
            .remove(0);
        assert_eq!(
            o.tools,
            ToolSupport::Unknown,
            "an openai endpoint starts unprobed"
        );
    }

    #[test]
    fn an_openai_endpoint_with_a_loopback_http_url_and_a_proxy_is_accepted() {
        let dir = TempDir::new();
        let loaded = doc(&dir, OPENAI);
        assert_eq!(loaded.problem, None);
        let e = &loaded.endpoints.endpoints[0];
        assert_eq!(e.context_tokens, Some(32768));
        assert_eq!(e.proxy.as_deref(), Some("http://127.0.0.1:3128"));
        assert_eq!(e.key_ref, None);
    }

    #[test]
    fn a_saved_list_reads_back_equal() {
        let dir = TempDir::new();
        let mut all = doc(&dir, ANTHROPIC).endpoints;
        all.endpoints.extend(doc(&dir, OPENAI).endpoints.endpoints);
        save(dir.path(), &all).unwrap();
        let back = load(dir.path()).unwrap();
        assert_eq!(back.problem, None);
        assert_eq!(back.endpoints, all);
        assert!(file_text(&dir).contains("schema_version = 1"));
        assert!(!dir.path().join("endpoints.toml.tmp").exists());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let dir = TempDir::new();
        let text = format!("{ANTHROPIC}\nfuture_key = 1\n");
        assert_eq!(doc(&dir, &text).problem, None);
    }

    /// `compat` and `fallbacks` were removed on 2026-11-24 (DESIGN.md 4.10.3).
    /// A file written before then still loads, whatever the value or protocol,
    /// and a save drops the keys.
    #[test]
    fn an_old_file_with_compat_or_fallbacks_still_loads_and_a_save_drops_them() {
        let dir = TempDir::new();
        // Both endpoints in one file; the second one's own version line would
        // be a TOML error.
        let lab = OPENAI.replace("schema_version = 1\n", "");
        let current = doc(&dir, &format!("{ANTHROPIC}{lab}")).endpoints;
        let old = format!(
            "{ANTHROPIC}compat = \"minimal\"\nfallbacks = false\n\
             {lab}compat = \"loose\"\nfallbacks = true\n"
        );
        let loaded = doc(&dir, &old);
        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.endpoints, current);
        save(dir.path(), &loaded.endpoints).unwrap();
        let text = file_text(&dir);
        assert!(
            !text.contains("compat") && !text.contains("fallbacks"),
            "{text}"
        );
    }

    /// Each case breaks one rule of DESIGN.md 4.10.3. The whole file is then
    /// refused and the reason names the key, so a typo does not silently
    /// shrink the list.
    fn refused(change: impl Fn(&str) -> String, key: &str) {
        let dir = TempDir::new();
        let text = change(ANTHROPIC);
        let loaded = doc(&dir, &text);
        assert!(
            loaded.endpoints.endpoints.is_empty(),
            "{key}: whole file refused"
        );
        let why = loaded
            .problem
            .unwrap_or_else(|| panic!("{key}: no problem reported"));
        assert!(why.contains(key), "{key}: reason {why:?} should name it");
        assert_eq!(
            file_text(&dir),
            text,
            "{key}: a refused file is never rewritten"
        );
    }

    #[test]
    fn out_of_range_values_refuse_the_whole_file_and_name_the_key() {
        refused(
            |t| t.replace("protocol = \"anthropic\"", "protocol = \"gemini\""),
            "protocol",
        );
        refused(
            |t| t.replace("location = \"cloud\"", "location = \"moon\""),
            "location",
        );
        refused(
            |t| t.replace("effort = \"xhigh\"", "effort = \"ultra\""),
            "effort",
        );
        refused(|t| t.replace("name = \"Anthropic\"", "name = \"\""), "name");
        refused(
            |t| {
                t.replace(
                    "name = \"Anthropic\"",
                    &format!("name = \"{}\"", "x".repeat(61)),
                )
            },
            "name",
        );
        refused(
            |t| t.replace("model = \"claude-opus-5-5\"", "model = \"  \""),
            "model",
        );
        refused(|t| t.replace("id = \"main\"", "id = \"endpoint\""), "id");
        refused(|t| t.replace("id = \"main\"", "id = \"Main\""), "id");
        refused(
            |t| t.replace("default = \"main\"", "default = \"ghost\""),
            "default",
        );
        refused(
            |t| t.replace("schema_version = 1", "schema_version = 2"),
            "schema_version",
        );
        refused(|t| t.replace("schema_version = 1", ""), "schema_version");
        refused(|t| format!("{t}\n[[[["), "endpoints.toml");
    }

    #[test]
    fn base_url_and_proxy_must_be_safe_shapes() {
        for (from, to) in [
            ("https://api.anthropic.com", "http://api.anthropic.com"),
            (
                "https://api.anthropic.com",
                "https://api.anthropic.com/?a=1",
            ),
            ("https://api.anthropic.com", "https://u:p@api.anthropic.com"),
            ("https://api.anthropic.com", "https://api.anthropic.com/#x"),
            ("https://api.anthropic.com", "ftp://api.anthropic.com"),
            ("https://api.anthropic.com", "https://"),
        ] {
            refused(|t| t.replace(from, to), "base_url");
        }
        for proxy in [
            "socks5://h:1080",
            "http://h",
            "http://h:0",
            "http://u:p@h:3128",
            "http://h:3128/x",
            "h:3128",
        ] {
            refused(|t| format!("{t}proxy = \"{proxy}\"\n"), "proxy");
        }
    }

    #[test]
    fn fields_for_the_other_protocol_and_a_foreign_key_ref_are_refused() {
        refused(
            |t| {
                t.replace(
                    "key_ref = \"cred://endpoint/main\"",
                    "key_ref = \"cred://endpoint/other\"",
                )
            },
            "key_ref",
        );
        refused(
            |t| {
                t.replace(
                    "key_ref = \"cred://endpoint/main\"",
                    "key_ref = \"cred://thor-a/ssh-login\"",
                )
            },
            "key_ref",
        );
        refused(|t| format!("{t}context_tokens = 4096\n"), "context_tokens");
        // effort is now accepted on both protocols (DESIGN.md 4.10.2).
        let result = doc(
            &TempDir::new(),
            &OPENAI.replace("context_tokens = 32768", "effort = \"high\""),
        );
        assert!(
            result.problem.is_none(),
            "effort on openai should be accepted"
        );
        let dir2 = TempDir::new();
        for bad in ["0", "999", "10000001"] {
            let why = doc(&dir2, &OPENAI.replace("32768", bad)).problem.unwrap();
            assert!(why.contains("context_tokens"), "{bad}: {why}");
        }
    }

    #[test]
    fn two_endpoints_with_the_same_id_refuse_the_file() {
        let dir = TempDir::new();
        // OPENAI carries its own schema_version line; a second one would be a
        // TOML error, and this test is about the id.
        let second = OPENAI
            .replace(
                "schema_version = 1
",
                "",
            )
            .replace("id = \"lab\"", "id = \"main\"");
        let why = doc(&dir, &format!("{ANTHROPIC}{second}")).problem.unwrap();
        assert!(why.contains("\"main\" appears twice"), "{why}");
    }

    #[test]
    fn save_refuses_an_invalid_list_and_leaves_the_old_file_alone() {
        let dir = TempDir::new();
        write(&dir, ANTHROPIC);
        let mut all = load(dir.path()).unwrap().endpoints;
        let mut dup = all.endpoints[0].clone();
        dup.name = "Second".into();
        all.endpoints.push(dup);
        assert!(matches!(
            save(dir.path(), &all),
            Err(StoreError::InvalidInput(_))
        ));
        assert_eq!(file_text(&dir), ANTHROPIC);
    }

    #[test]
    fn the_file_holds_the_key_reference_and_never_the_key() {
        let dir = TempDir::new();
        let vault = mock_vault();
        let all = doc(&dir, ANTHROPIC).endpoints;
        let reference = all.endpoints[0].key_ref.clone().unwrap();
        vault
            .save(&reference, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();
        save(dir.path(), &all).unwrap();
        let text = file_text(&dir);
        assert!(text.contains("cred://endpoint/main"));
        assert!(
            !text.contains("CANARY"),
            "the key must never reach endpoints.toml"
        );
    }

    #[test]
    fn deleting_an_endpoint_deletes_its_key_and_clears_a_default_that_pointed_at_it() {
        let dir = TempDir::new();
        let vault = mock_vault();
        let all = doc(&dir, ANTHROPIC).endpoints;
        let reference = all.endpoints[0].key_ref.clone().unwrap();
        vault
            .save(&reference, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();

        delete_endpoint(dir.path(), &vault, &all.endpoints[0].id).unwrap();

        assert!(!vault.exists(&reference).unwrap());
        let after = load(dir.path()).unwrap();
        assert!(after.endpoints.endpoints.is_empty());
        assert_eq!(after.endpoints.default, None);
    }

    #[test]
    fn deleting_an_endpoint_that_never_had_a_key_still_works() {
        let dir = TempDir::new();
        let all = doc(&dir, OPENAI).endpoints;
        delete_endpoint(dir.path(), &mock_vault(), &all.endpoints[0].id).unwrap();
        assert!(load(dir.path()).unwrap().endpoints.endpoints.is_empty());
    }

    #[test]
    fn deleting_an_unknown_endpoint_is_not_found_and_changes_nothing() {
        let dir = TempDir::new();
        write(&dir, ANTHROPIC);
        let ghost = EndpointId::new("ghost").unwrap();
        assert!(matches!(
            delete_endpoint(dir.path(), &mock_vault(), &ghost),
            Err(StoreError::NotFound(_))
        ));
        assert_eq!(file_text(&dir), ANTHROPIC);
    }

    #[test]
    fn deleting_never_overwrites_a_file_the_person_broke_by_hand() {
        let dir = TempDir::new();
        let broken = ANTHROPIC.replace("effort = \"xhigh\"", "effort = \"ultra\"");
        write(&dir, &broken);
        let main = EndpointId::new("main").unwrap();
        assert!(delete_endpoint(dir.path(), &mock_vault(), &main).is_err());
        assert_eq!(file_text(&dir), broken);
    }

    fn first(text: &str) -> Endpoint {
        doc(&TempDir::new(), text).endpoints.endpoints.remove(0)
    }

    #[test]
    fn the_target_is_the_host_and_port_the_connection_goes_to() {
        assert_eq!(
            first(ANTHROPIC).target(),
            ("api.anthropic.com".to_owned(), 443)
        );
        assert_eq!(first(OPENAI).target(), ("127.0.0.1".to_owned(), 8000));
        let plain = ANTHROPIC.replace(
            "https://api.anthropic.com",
            "https://gw.example.com:8443/base",
        );
        assert_eq!(first(&plain).target(), ("gw.example.com".to_owned(), 8443));
        let v6 = OPENAI.replace("http://127.0.0.1:8000/v1", "http://[::1]:11434/v1");
        assert_eq!(first(&v6).target(), ("::1".to_owned(), 11434));
        let local = OPENAI.replace("http://127.0.0.1:8000/v1", "http://localhost/v1");
        assert_eq!(first(&local).target(), ("localhost".to_owned(), 80));
    }

    #[test]
    fn the_proxy_target_is_checked_next_to_the_endpoint() {
        assert_eq!(
            first(OPENAI).proxy_target(),
            Some(("127.0.0.1".to_owned(), 3128))
        );
        assert_eq!(first(ANTHROPIC).proxy_target(), None);
    }

    fn named(id: &str) -> Endpoint {
        let mut e = first(ANTHROPIC);
        e.id = EndpointId::new(id).unwrap();
        e.key_ref = None;
        e
    }

    #[test]
    fn a_suggested_id_comes_from_the_name_and_avoids_taken_ones() {
        let taken = [named("my-vllm")];
        assert_eq!(suggest_id("Lab vLLM", &taken).as_str(), "lab-vllm");
        assert_eq!(suggest_id("My vLLM", &taken).as_str(), "my-vllm-2");
    }

    #[test]
    fn a_suggested_id_is_never_the_reserved_word_or_empty() {
        assert_eq!(suggest_id("Endpoint", &[]).as_str(), "endpoint-2");
        assert_eq!(suggest_id("本地模型", &[]).as_str(), "model");
        assert_eq!(suggest_id("  ", &[]).as_str(), "model");
        assert_eq!(suggest_id(&"x".repeat(100), &[]).as_str().len(), 32);
    }
}
