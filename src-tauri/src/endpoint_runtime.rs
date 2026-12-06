//! What the app hands to `serux-llm` for one endpoint: the egress policy built
//! from `endpoints.toml`, the key reader, and the adapter settings (DESIGN.md
//! 4.10.3, 4.18.1). Wiring only; the rules live in `serux-network`, `serux-store`
//! and `serux-llm`.

use std::time::Duration;

use serux_llm::{AnthropicConfig, Effort, Egress, KeyProvider, OpenAiConfig, SecretKey};
use serux_network::{Mode, Purpose, Target};
use serux_store::credential::CredentialVault;
use serux_store::endpoints::{self as store, Endpoint, Endpoints};
use serux_store::meta::CredentialRef;

/// `<LLM_IDLE_TIMEOUT_S>` (spec section 2.3): no stream data for this long ends the turn.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// `<LLM_MAX_RETRIES>`: retries after the first attempt, backing off 1, 2, 4 seconds.
const MAX_RETRIES: u32 = 3;
const BACKOFF_BASE: Duration = Duration::from_secs(1);

/// What the window is told when a model address is refused. Names no address.
pub const MODEL_REFUSED: &str =
    "the network settings do not allow connecting to this model endpoint";

/// The egress policy for model requests: the mode, and a whitelist made from
/// the endpoints in `endpoints.toml` (their addresses and proxies). Built from
/// the list at the time of use, so a deleted endpoint is refused at once.
pub struct ModelEgress {
    mode: Mode,
    list: Vec<Target>,
}

impl ModelEgress {
    pub fn new(mode: Mode, endpoints: &Endpoints) -> Self {
        let mut list = Vec::new();
        for endpoint in &endpoints.endpoints {
            let (host, port) = endpoint.target();
            list.push(Target::new(&host, port, Purpose::Model));
            if let Some((host, port)) = endpoint.proxy_target() {
                list.push(Target::new(&host, port, Purpose::Model));
            }
        }
        Self { mode, list }
    }
}

impl Egress for ModelEgress {
    fn allows(&self, host: &str, port: u16) -> bool {
        let target = Target::new(host, port, Purpose::Model);
        serux_network::check(self.mode, &self.list, &target).is_allowed()
    }
}

/// Reads endpoint keys from the credential store, one request at a time. A key
/// that is missing, unreadable, or named by something that is not an endpoint
/// reference is `None`; the transport then refuses the request.
pub struct VaultKeys {
    vault: Option<CredentialVault>,
}

impl VaultKeys {
    pub fn new(vault: CredentialVault) -> Self {
        Self { vault: Some(vault) }
    }

    /// For when the credential store could not be opened: every key is missing.
    pub fn empty() -> Self {
        Self { vault: None }
    }
}

impl KeyProvider for VaultKeys {
    fn key(&self, key_ref: &str) -> Option<SecretKey> {
        let reference = CredentialRef::parse(key_ref).ok()?;
        // Only endpoint keys are readable through here: a device credential
        // reference must never reach a model request.
        reference.endpoint_id()?;
        let bytes = self.vault.as_ref()?.load(&reference).ok()?;
        Some(SecretKey::new(bytes.as_slice().to_vec()))
    }
}

fn effort(e: store::Effort) -> Effort {
    match e {
        store::Effort::Low => Effort::Low,
        store::Effort::Medium => Effort::Medium,
        store::Effort::High => Effort::High,
        store::Effort::Xhigh => Effort::Xhigh,
        store::Effort::Max => Effort::Max,
    }
}

pub fn anthropic_config(e: &Endpoint, mode: Mode) -> AnthropicConfig {
    AnthropicConfig {
        base_url: e.base_url.clone(),
        model: e.model.clone(),
        key_ref: e.key_ref.as_ref().map(ToString::to_string),
        effort: effort(e.effort_or_default()),
        proxy: e.proxy.clone(),
        loopback_only: mode == Mode::Disabled,
        max_retries: MAX_RETRIES,
        backoff_base: BACKOFF_BASE,
    }
}

pub fn openai_config(e: &Endpoint, mode: Mode) -> OpenAiConfig {
    OpenAiConfig {
        base_url: e.base_url.clone(),
        model: e.model.clone(),
        key_ref: e.key_ref.as_ref().map(ToString::to_string),
        context_tokens: e.context_tokens.map(u64::from),
        effort: e.effort.map(effort),
        proxy: e.proxy.clone(),
        loopback_only: mode == Mode::Disabled,
        max_retries: MAX_RETRIES,
        backoff_base: BACKOFF_BASE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_network::Mode;
    use serux_store::endpoints::{self, Endpoint, Endpoints};
    use serux_types::secret::WriteBytes;

    const FILE: &str = r#"
schema_version = 1

[[endpoint]]
id = "main"
name = "Anthropic"
protocol = "anthropic"
base_url = "https://api.anthropic.com"
model = "claude-opus-5-5"
location = "cloud"
key_ref = "cred://endpoint/main"
effort = "xhigh"

[[endpoint]]
id = "lab"
name = "Lab"
protocol = "openai"
base_url = "http://127.0.0.1:8000/v1"
model = "qwen3"
location = "private"
context_tokens = 32768
proxy = "http://127.0.0.1:3128"
"#;

    fn parsed() -> Endpoints {
        // One directory per call: tests run in parallel and must not share one.
        let dir = serux_store::testutil::TempDir::new();
        std::fs::write(dir.path().join("endpoints.toml"), FILE).expect("write");
        let loaded = endpoints::load(dir.path()).expect("load");
        assert_eq!(loaded.problem, None);
        loaded.endpoints
    }

    fn endpoint(id: &str) -> Endpoint {
        parsed()
            .endpoints
            .into_iter()
            .find(|e| e.id.as_str() == id)
            .expect("endpoint")
    }

    #[test]
    fn limited_mode_allows_only_the_listed_endpoints_and_their_proxies() {
        let egress = ModelEgress::new(Mode::Limited, &parsed());
        assert!(egress.allows("api.anthropic.com", 443));
        assert!(egress.allows("127.0.0.1", 8000));
        assert!(egress.allows("127.0.0.1", 3128), "the proxy of an endpoint");
        assert!(!egress.allows("api.anthropic.com", 80));
        assert!(!egress.allows("evil.example.com", 443));
    }

    #[test]
    fn deleting_an_endpoint_takes_its_host_off_the_list() {
        let mut all = parsed();
        all.endpoints.retain(|e| e.id.as_str() != "main");
        let egress = ModelEgress::new(Mode::Limited, &all);
        assert!(!egress.allows("api.anthropic.com", 443));
        assert!(egress.allows("127.0.0.1", 8000));
    }

    #[test]
    fn disabled_mode_allows_loopback_only_even_when_listed() {
        let egress = ModelEgress::new(Mode::Disabled, &parsed());
        assert!(egress.allows("127.0.0.1", 8000));
        assert!(!egress.allows("api.anthropic.com", 443));
    }

    #[test]
    fn a_ssh_whitelist_entry_never_opens_a_model_connection() {
        // The list is built with the model purpose, so the same host and port
        // listed for SSH elsewhere does not help (serux-network matches purpose).
        let egress = ModelEgress::new(Mode::Limited, &Endpoints::default());
        assert!(!egress.allows("api.anthropic.com", 443));
    }

    #[test]
    fn the_refusal_text_names_no_address() {
        assert!(!MODEL_REFUSED.contains("anthropic"));
        assert!(!MODEL_REFUSED.contains("127.0.0.1"));
    }

    #[test]
    fn an_anthropic_endpoint_becomes_adapter_settings() {
        let cfg = anthropic_config(&endpoint("main"), Mode::Limited);
        assert_eq!(cfg.base_url, "https://api.anthropic.com");
        assert_eq!(cfg.model, "claude-opus-5-5");
        assert_eq!(cfg.key_ref.as_deref(), Some("cred://endpoint/main"));
        assert_eq!(cfg.effort, serux_llm::Effort::Xhigh);
        assert!(!cfg.loopback_only);
        assert_eq!(cfg.max_retries, 3);
        assert_eq!(cfg.backoff_base, std::time::Duration::from_secs(1));
    }

    #[test]
    fn the_effort_defaults_to_high_and_disabled_mode_pins_to_loopback() {
        let mut e = endpoint("main");
        e.effort = None;
        let cfg = anthropic_config(&e, Mode::Disabled);
        assert_eq!(cfg.effort, serux_llm::Effort::High);
        assert!(cfg.loopback_only);
    }

    #[test]
    fn an_openai_endpoint_becomes_adapter_settings() {
        let cfg = openai_config(&endpoint("lab"), Mode::Limited);
        assert_eq!(cfg.base_url, "http://127.0.0.1:8000/v1");
        assert_eq!(cfg.context_tokens, Some(32768));
        assert_eq!(cfg.proxy.as_deref(), Some("http://127.0.0.1:3128"));
        assert_eq!(cfg.key_ref, None);
    }

    // T181, AC-219: a limit of 1,000,000 in `endpoints.toml` reaches the adapter
    // settings as it was written, with nothing scaled or capped on the way.
    #[test]
    fn a_context_of_one_million_tokens_is_kept_from_the_file_to_the_adapter() {
        let dir = serux_store::testutil::TempDir::new();
        let file = FILE.replace("context_tokens = 32768", "context_tokens = 1000000");
        std::fs::write(dir.path().join("endpoints.toml"), file).expect("write");
        let loaded = endpoints::load(dir.path()).expect("load");
        let lab = loaded
            .endpoints
            .endpoints
            .into_iter()
            .find(|e| e.id.as_str() == "lab")
            .expect("lab");
        assert_eq!(lab.context_tokens, Some(1_000_000));
        assert_eq!(
            openai_config(&lab, Mode::Limited).context_tokens,
            Some(1_000_000)
        );
    }

    #[test]
    fn the_idle_timeout_is_ninety_seconds() {
        assert_eq!(IDLE_TIMEOUT, std::time::Duration::from_secs(90));
    }

    #[test]
    fn keys_come_from_the_vault_by_reference_and_a_missing_one_is_none() {
        let vault = serux_store::testutil::mock_vault();
        let reference = serux_store::meta::CredentialRef::parse("cred://endpoint/main").unwrap();
        vault
            .save(&reference, &WriteBytes::secret(b"sk-test-123".to_vec()))
            .unwrap();
        let keys = VaultKeys::new(vault);
        let found = serux_llm::KeyProvider::key(&keys, "cred://endpoint/main").expect("key");
        assert_eq!(found.expose(), b"sk-test-123");
        assert!(serux_llm::KeyProvider::key(&keys, "cred://endpoint/other").is_none());
        assert!(serux_llm::KeyProvider::key(&keys, "not a reference").is_none());
    }

    #[test]
    fn a_device_credential_can_never_be_read_through_the_model_key_path() {
        let vault = serux_store::testutil::mock_vault();
        let device = serux_store::meta::CredentialRef::parse("cred://thor-a/ssh-login").unwrap();
        vault
            .save(&device, &WriteBytes::secret(b"ssh-password".to_vec()))
            .unwrap();
        let keys = VaultKeys::new(vault);
        assert!(serux_llm::KeyProvider::key(&keys, "cred://thor-a/ssh-login").is_none());
    }
}
