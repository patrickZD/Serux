//! The AI conversation as the window sees it (T56, DESIGN.md 4.9.9): the Tauri
//! commands, and the app side of the ports `serux-agent` defines. This file only
//! wires: the rules live in `serux-agent`, `serux-store` and `serux-llm`.
//!
//! One `Conversation` per device, created on first use and kept for the life of
//! the process. Nothing here touches a manual terminal (RL-06): a failure on
//! the AI side is an event for the AI panel.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serux_agent::ports::{
    EventSink, Gate, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved,
    TurnCtx, TurnPort,
};
use serux_agent::prompt::{ConnectionInfo, ContextInfo};
use serux_agent::redact::{build_redactor, Category, CustomMap, RedactorConfig, RedactorSource};
use serux_agent::{
    AiEvent, Conversation, EndpointRef, OpError, Preview, Reference, Snapshot, TextRedactor,
    Zeroizing,
};
use serux_llm::{Adapter, AnthropicAdapter, LlmError, OpenAiAdapter, RedactError, Redactor};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_store::endpoints::{self, Endpoint, Endpoints};
use serux_store::meta::ConnectionConfig;
use serux_types::ids::EndpointId;
use tauri::ipc::Channel;
use time::OffsetDateTime;
use tokio::runtime::Handle;

use crate::catalog::CatalogState;
use crate::chat_log;
use crate::consent::{Answer, Consent, ConsentError, Gate as AppGate};
use crate::device_session::DeviceSessions;
use crate::egress::mode_in;
use crate::endpoint_runtime::{
    anthropic_config, openai_config, ModelEgress, VaultKeys, IDLE_TIMEOUT,
};

/// Context size assumed for an Anthropic endpoint (the design only fixes the
/// OpenAI-compatible default). Smaller than the real models' size, so the
/// "context is getting full" notice comes early rather than late.
const ANTHROPIC_CONTEXT_TOKENS: u64 = 200_000;
/// Lines of one reference card, at most.
const MAX_REF_LINES: u64 = 500;

/// Everything the app side needs, behind one door, so tests can give it a
/// temporary home and an in-memory credential store.
pub trait Env: Send + Sync + 'static {
    fn home(&self) -> &Path;
    fn catalog(&self) -> &CatalogState;
    fn consent(&self) -> &Consent;
    fn sessions(&self) -> &DeviceSessions;
    fn vault(&self) -> Result<CredentialVault, CredentialError>;
    /// Makes the redactor fail on purpose (AC-71). Tests only.
    #[cfg(test)]
    fn redactor_fault(&self) -> Option<serux_agent::redact::FaultSwitch> {
        None
    }
}

/// `Env` backed by the running Tauri app.
pub struct TauriEnv {
    app: tauri::AppHandle,
    home: std::path::PathBuf,
}

impl TauriEnv {
    pub fn new(app: tauri::AppHandle, home: std::path::PathBuf) -> Self {
        Self { app, home }
    }
}

impl Env for TauriEnv {
    fn home(&self) -> &Path {
        &self.home
    }
    fn catalog(&self) -> &CatalogState {
        use tauri::Manager;
        self.app.state::<CatalogState>().inner()
    }
    fn consent(&self) -> &Consent {
        use tauri::Manager;
        self.app.state::<Consent>().inner()
    }
    fn sessions(&self) -> &DeviceSessions {
        use tauri::Manager;
        self.app.state::<Arc<DeviceSessions>>().inner()
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        CredentialVault::os()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- credentials -----------------------------------------------------------

/// Hands the redactor the values it must find: this device's credentials (from
/// the connections of its session) and every endpoint key. Read at the start of
/// each turn and dropped, zeroed, with the redactor (ADR-0043 D-P).
struct Preloaded(Vec<Zeroizing<String>>);

impl RedactorSource for Preloaded {
    fn load_secrets(&self) -> Result<Vec<Zeroizing<String>>, String> {
        Ok(self.0.clone())
    }
}

fn secret_refs(
    env: &dyn Env,
    device: &str,
    all: &Endpoints,
) -> Vec<serux_store::meta::CredentialRef> {
    let mut refs: Vec<_> = all
        .endpoints
        .iter()
        .filter_map(|e| e.key_ref.clone())
        .collect();
    let meta = env
        .sessions()
        .dir_of(device)
        .and_then(|dir| serux_store::meta::read_meta(&dir).ok());
    for connection in meta.iter().flat_map(|m| &m.connections) {
        refs.extend(connection.credential_ref.clone());
    }
    refs
}

/// Read every credential value. A value that is not stored is skipped; a store
/// that cannot be read means nothing is sent (RL-08).
fn load_secrets(
    env: &dyn Env,
    device: &str,
    all: &Endpoints,
) -> Result<Vec<Zeroizing<String>>, CredentialError> {
    let refs = secret_refs(env, device, all);
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let vault = env.vault()?;
    let mut out = Vec::new();
    for reference in &refs {
        match vault.load(reference) {
            Ok(bytes) => out.push(Zeroizing::new(
                String::from_utf8_lossy(bytes.as_slice()).into_owned(),
            )),
            Err(CredentialError::NotFound) => {}
            Err(other) => return Err(other),
        }
    }
    Ok(out)
}

// ---- the request side of one turn ------------------------------------------

#[derive(Clone)]
struct Ids {
    device: String,
    endpoint_id: String,
    model: String,
    turn: u64,
    prompt_version: &'static str,
}

impl Ids {
    fn ctx(&self) -> chat_log::TurnCtx<'_> {
        chat_log::TurnCtx {
            device: &self.device,
            endpoint_id: &self.endpoint_id,
            model: &self.model,
            turn: self.turn,
            prompt_version: self.prompt_version,
        }
    }
}

/// Redacts through `chat_log::redact_turn`, so a failure is written to the
/// audit log as `llm.error` (category `redaction`) and the caller sends nothing.
struct LoggedRedactor {
    env: Arc<dyn Env>,
    ids: Ids,
    inner: TextRedactor,
}

impl Redactor for LoggedRedactor {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        let now = OffsetDateTime::now_utc();
        chat_log::redact_turn(self.env.sessions(), &self.ids.ctx(), now, &self.inner, raw)
            .map_err(|r| RedactError(r.code().to_owned()))
    }
}

struct AppPort {
    env: Arc<dyn Env>,
    ids: Ids,
    endpoint: Endpoint,
    redactor: LoggedRedactor,
    secrets: Vec<Zeroizing<String>>,
}

impl AppPort {
    fn secret_strs(&self) -> Vec<&str> {
        self.secrets.iter().map(|s| s.as_str()).collect()
    }
}

fn refusal_of(r: chat_log::Refusal) -> Refusal {
    match r {
        chat_log::Refusal::Redaction => Refusal::Redaction,
        chat_log::Refusal::Audit => Refusal::Audit,
        chat_log::Refusal::Credential => Refusal::Credential,
    }
}

/// Placeholders the redactor left in the content: the `redaction_hits` number.
fn redaction_hits(body: &serde_json::Value) -> usize {
    let text = body.to_string();
    text.matches("<REDACTED:").count() + text.matches("<CUSTOM_").count()
}

impl TurnPort for AppPort {
    fn redactor(&self) -> &dyn Redactor {
        &self.redactor
    }

    fn gate(&self, redacted: &str) -> Result<Gate, Refusal> {
        let env = &self.env;
        let gate = env
            .consent()
            .check(
                env.catalog(),
                env.sessions(),
                &self.ids.device,
                &self.endpoint,
                redacted,
            )
            .map_err(|e| match e {
                ConsentError::Audit => Refusal::Audit,
                ConsentError::Catalog(_) => Refusal::Unavailable,
            })?;
        Ok(match gate {
            AppGate::Proceed => Gate::Proceed,
            AppGate::Need(n) => Gate::Need {
                endpoint_name: n.endpoint_name,
                preview: Preview {
                    text: n.preview.text,
                    bytes: n.preview.bytes,
                    truncated: n.preview.truncated,
                },
            },
        })
    }

    fn start_request(&self, body: &serde_json::Value, bytes: usize) -> Result<(), Refusal> {
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        chat_log::start_request(
            self.env.sessions(),
            &self.ids.ctx(),
            now,
            body,
            bytes,
            redaction_hits(body),
            &secrets,
        )
        .map(|_| ())
        .map_err(refusal_of)
    }

    fn record_response(&self, body: &serde_json::Value, usage: Option<&serde_json::Value>) {
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        // A chat log that cannot be written only warns (DESIGN.md 4.13).
        let _ = chat_log::record_response(
            self.env.sessions(),
            &self.ids.ctx(),
            now,
            body,
            usage,
            &secrets,
        );
    }

    fn record_error(&self, error: &LlmError) {
        let now = OffsetDateTime::now_utc();
        chat_log::record_error(self.env.sessions(), &self.ids.ctx(), now, error);
    }
}

// ---- the app side of the conversation --------------------------------------

/// Reads credentials, device settings and the session record for the turns.
pub struct AppOutbound {
    env: Arc<dyn Env>,
    /// Numbering of custom words, stable for a device while the app runs.
    words: Mutex<HashMap<String, Arc<CustomMap>>>,
}

impl AppOutbound {
    pub fn new(env: Arc<dyn Env>) -> Self {
        Self {
            env,
            words: Mutex::new(HashMap::new()),
        }
    }

    fn config_for(&self, device: &str) -> Result<RedactorConfig, Refusal> {
        let catalog = self.env.catalog();
        let settings = catalog.device(device).map_err(|_| Refusal::Unavailable)?;
        let custom_words = catalog
            .custom_terms_of(device)
            .map_err(|_| Refusal::Unavailable)?;
        // A name that is not a category switches nothing off.
        let disabled = settings
            .redaction_off
            .iter()
            .filter_map(|name| Category::ALL.into_iter().find(|c| c.label() == name))
            .collect();
        Ok(RedactorConfig {
            disabled,
            custom_words,
        })
    }

    fn map_for(&self, device: &str) -> Arc<CustomMap> {
        lock(&self.words)
            .entry(device.to_owned())
            .or_default()
            .clone()
    }
}

/// Redaction that cannot be set up is the same as redaction that failed: the
/// reason is written to the audit log and nothing is sent.
fn refuse(env: &dyn Env, ids: &Ids) -> Refusal {
    let now = OffsetDateTime::now_utc();
    refusal_of(chat_log::refuse_redaction(env.sessions(), &ids.ctx(), now))
}

impl Outbound for AppOutbound {
    fn begin_turn(&self, ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
        let ids = Ids {
            device: ctx.device.clone(),
            endpoint_id: ctx.endpoint_id.clone(),
            model: ctx.model.clone(),
            turn: ctx.turn,
            prompt_version: ctx.prompt_version,
        };
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| Refusal::Unavailable)?;
        if loaded.problem.is_some() {
            return Err(Refusal::Unavailable);
        }
        let endpoint = loaded
            .endpoints
            .endpoints
            .iter()
            .find(|e| e.id.as_str() == ids.endpoint_id)
            .cloned()
            .ok_or(Refusal::Unavailable)?;
        let config = self.config_for(&ids.device)?;
        let secrets =
            load_secrets(env, &ids.device, &loaded.endpoints).map_err(|_| refuse(env, &ids))?;
        let source = Preloaded(secrets.clone());
        let built = build_redactor(&source, config, self.map_for(&ids.device));
        let inner = built.map_err(|_| refuse(env, &ids))?;
        #[cfg(test)]
        let inner = match env.redactor_fault() {
            Some(fault) => inner.with_fault(fault),
            None => inner,
        };
        let redactor = LoggedRedactor {
            env: self.env.clone(),
            ids: ids.clone(),
            inner,
        };
        Ok(Box::new(AppPort {
            env: self.env.clone(),
            ids,
            endpoint,
            redactor,
            secrets,
        }))
    }

    fn has_session(&self, device: &str) -> bool {
        self.env.sessions().dir_of(device).is_some()
    }

    fn context(&self, device: &str) -> ContextInfo {
        let snapshot = self.env.catalog().snapshot_of(device).ok();
        let connections = self
            .env
            .sessions()
            .dir_of(device)
            .and_then(|d| serux_store::meta::read_meta(&d).ok());
        ContextInfo {
            device_name: snapshot
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default(),
            model_no: snapshot.as_ref().and_then(|s| s.model_no.clone()),
            software_version: snapshot.as_ref().and_then(|s| s.software_version.clone()),
            customer_tags: snapshot
                .iter()
                .flat_map(|s| s.tags.iter().map(|t| t.name.clone()))
                .collect(),
            connections: connections
                .iter()
                .flat_map(|m| &m.connections)
                .map(|c| ConnectionInfo {
                    id: c.id.to_string(),
                    kind: match c.config {
                        ConnectionConfig::Serial { .. } => "serial",
                        ConnectionConfig::Ssh { .. } => "ssh",
                    }
                    .to_owned(),
                    // The live state is not kept anywhere this file may read.
                    state: None,
                })
                .collect(),
        }
    }

    fn read_ref(&self, device: &str, reference: &Reference) -> Result<String, RefError> {
        let dir = self
            .env
            .sessions()
            .dir_of(device)
            .ok_or(RefError::Unavailable)?;
        let session = dir
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(RefError::Unavailable)?;
        let count = usize::try_from(reference.count.min(MAX_REF_LINES)).unwrap_or(0);
        let lines = serux_store::export_files::record_window(
            self.env.home(),
            session,
            &reference.connection,
            reference.from_line,
            count,
        )
        .map_err(|_| RefError::Unavailable)?;
        let numbered = lines
            .iter()
            .zip(reference.from_line..)
            .map(|(l, n)| format!("{n}: {}", l.text));
        Ok(numbered.collect::<Vec<_>>().join("\n"))
    }
}

// ---- endpoints -------------------------------------------------------------

pub struct AppProviders {
    env: Arc<dyn Env>,
}

impl AppProviders {
    pub fn new(env: Arc<dyn Env>) -> Self {
        Self { env }
    }
}

fn chosen<'a>(
    all: &'a Endpoints,
    wanted: Option<&str>,
    device: Option<&EndpointId>,
) -> Option<&'a Endpoint> {
    let id = wanted
        .or(device.map(EndpointId::as_str))
        .or(all.default.as_ref().map(EndpointId::as_str))?;
    all.endpoints.iter().find(|e| e.id.as_str() == id)
}

fn adapter_for(
    e: &Endpoint,
    mode: serux_network::Mode,
) -> Result<(Adapter, Protocol, u64), LlmError> {
    match e.protocol {
        endpoints::Protocol::Anthropic => Ok((
            Adapter::Anthropic(AnthropicAdapter::new(anthropic_config(e, mode))?),
            Protocol::Anthropic,
            ANTHROPIC_CONTEXT_TOKENS,
        )),
        endpoints::Protocol::Openai => {
            let tokens = e
                .context_tokens
                .map_or(serux_agent::budget::DEFAULT_CONTEXT_TOKENS, u64::from);
            Ok((
                Adapter::OpenAi(OpenAiAdapter::new(openai_config(e, mode))?),
                Protocol::OpenAi,
                tokens,
            ))
        }
    }
}

impl Providers for AppProviders {
    fn resolve(&self, device: &str, wanted: Option<&str>) -> Result<Resolved, ResolveError> {
        let home = self.env.home();
        let loaded = endpoints::load(home).map_err(|_| ResolveError::NoEndpoint)?;
        if loaded.problem.is_some() {
            return Err(ResolveError::NoEndpoint);
        }
        let all = loaded.endpoints;
        let own = self
            .env
            .catalog()
            .device(device)
            .ok()
            .and_then(|d| d.endpoint);
        let e = chosen(&all, wanted, own.as_ref()).ok_or(ResolveError::NoEndpoint)?;
        let mode = mode_in(home);
        let (adapter, protocol, context_tokens) =
            adapter_for(e, mode).map_err(|_| ResolveError::NoEndpoint)?;
        let keys = match self.env.vault() {
            Ok(vault) => VaultKeys::new(vault),
            Err(_) => VaultKeys::empty(),
        };
        Ok(Resolved {
            endpoint: EndpointRef {
                id: e.id.to_string(),
                name: e.name.clone(),
                model: e.model.clone(),
                context_tokens,
            },
            protocol,
            adapter,
            // The whitelist is built from the file as it is now.
            egress: Arc::new(ModelEgress::new(mode, &all)),
            keys: Arc::new(keys),
            idle_timeout: IDLE_TIMEOUT,
        })
    }
}

// ---- state and commands ----------------------------------------------------

struct ChannelSink(Channel<AiEvent>);

impl EventSink for ChannelSink {
    fn send(&self, event: &AiEvent) -> bool {
        self.0.send(event.clone()).is_ok()
    }
}

/// A conversation and the session it belongs to.
struct Slot {
    conversation: Conversation,
    /// The session directory the conversation started in.
    session: Option<PathBuf>,
}

/// The conversations of the running app.
pub struct AiState {
    env: Arc<dyn Env>,
    outbound: Arc<dyn Outbound>,
    providers: Arc<dyn Providers>,
    handle: Handle,
    conversations: Mutex<HashMap<String, Slot>>,
}

impl AiState {
    pub fn new(env: Arc<dyn Env>, handle: Handle) -> Self {
        let outbound = Arc::new(AppOutbound::new(env.clone()));
        let providers = Arc::new(AppProviders::new(env.clone()));
        Self::with_parts(env, handle, outbound, providers)
    }

    pub fn with_parts(
        env: Arc<dyn Env>,
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
    ) -> Self {
        Self {
            env,
            outbound,
            providers,
            handle,
            conversations: Mutex::new(HashMap::new()),
        }
    }

    fn fresh(&self, device: &str) -> Conversation {
        Conversation::new(
            device,
            self.handle.clone(),
            self.outbound.clone(),
            self.providers.clone(),
        )
    }

    /// The device's conversation, kept in step with its session (AC-75). When
    /// the session it started in is gone, it is ended; when a new session has
    /// begun, a new, empty conversation takes its place. Checked on every call
    /// so the app's connection code does not have to know about conversations.
    pub fn conversation(&self, device: &str) -> Conversation {
        let current = self.env.sessions().dir_of(device);
        let mut map = lock(&self.conversations);
        let slot = map.entry(device.to_owned()).or_insert_with(|| Slot {
            conversation: self.fresh(device),
            session: current.clone(),
        });
        match (&slot.session, &current) {
            (None, Some(_)) => slot.session = current,
            (Some(old), None) if slot.session.is_some() => {
                let _ = old;
                slot.conversation.end();
            }
            (Some(old), Some(now)) if old != now => {
                slot.conversation.end();
                slot.conversation = self.fresh(device);
                slot.session = current;
            }
            _ => {}
        }
        slot.conversation.clone()
    }

    /// The device's last connection closed. The app's connection code may call
    /// this at once; `conversation` finds out on its own at the next call.
    pub fn connection_closed(&self, device: &str) {
        let _ = self.conversation(device);
    }

    /// The window's answer to `NeedConsent` has been stored (`Consent::answer`):
    /// let the waiting turn go on, or end as declined. Nothing waiting is fine,
    /// the answer may come from the device panel.
    pub fn resume(&self, device: &str, answer: Answer) {
        let _ = self.conversation(device).consent(answer == Answer::Send);
    }

    /// The answer could not be stored: the waiting turn ends, nothing is sent.
    pub fn consent_not_saved(&self, device: &str) {
        let _ = self.conversation(device).consent(false);
    }
}

mod commands {
    use super::*;
    use tauri::State;

    #[tauri::command]
    pub fn ai_attach(
        device: String,
        on_event: Channel<AiEvent>,
        ai: State<'_, AiState>,
    ) -> Snapshot {
        ai.conversation(&device)
            .attach(Box::new(ChannelSink(on_event)))
    }

    #[tauri::command]
    pub fn ai_send(
        device: String,
        text: String,
        refs: Vec<Reference>,
        confirm_large: bool,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        ai.conversation(&device).send(text, refs, confirm_large)
    }

    #[tauri::command]
    pub fn ai_stop(device: String, ai: State<'_, AiState>) {
        ai.conversation(&device).stop();
    }

    #[tauri::command]
    pub fn ai_retry(device: String, ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.conversation(&device).retry()
    }

    #[tauri::command]
    pub fn ai_continue(device: String, ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.conversation(&device).continue_steps()
    }

    #[tauri::command]
    pub fn ai_switch_endpoint(
        device: String,
        endpoint_id: String,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        ai.conversation(&device).switch_endpoint(&endpoint_id)
    }

    #[tauri::command]
    pub fn ai_new(device: String, ai: State<'_, AiState>) {
        ai.conversation(&device).new_chat();
    }
}

pub use commands::*;

#[cfg(test)]
#[path = "ai_commands_tests.rs"]
mod tests;
