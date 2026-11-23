//! The AI conversation as the window sees it (T56, DESIGN.md 4.9.9): the Tauri
//! commands, and the app side of the ports `serux-agent` defines. This file only
//! wires: the rules live in `serux-agent`, `serux-store` and `serux-llm`.
//!
//! One `Conversation` for the whole app (DESIGN.md 4.9.13): it belongs to no
//! device and no connection, and its files live in its own directory. Nothing here touches a manual terminal (RL-06): a failure on
//! the AI side is an event for the AI panel.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};

use serux_agent::ports::{
    EventSink, Gate, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved,
    TurnCtx, TurnPort,
};
use serux_agent::prompt::{self, ConnectionInfo, ContextInfo, ResolvedRef};
use serux_agent::redact::{build_redactor, Category, CustomMap, RedactorConfig, RedactorSource};
use serux_agent::tools::ToolEnv;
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

use crate::ai_reader::{tool_env, AiReader, EnvSource};
use crate::catalog::{CatalogError, CatalogState};
use crate::chat_log;
use crate::consent::{Answer, Consent, ConsentError, Gate as AppGate, NO_DEVICE};
use crate::conversation_sink::{AppSink, ConversationFiles, RequestNote};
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
    /// The files of the active conversation (audit, `chat.jsonl`, `meta.json`).
    fn conversation(&self) -> &ConversationFiles;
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
    fn conversation(&self) -> &ConversationFiles {
        use tauri::Manager;
        self.app.state::<Arc<ConversationFiles>>().inner()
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
    device: Option<&str>,
    all: &Endpoints,
) -> Vec<serux_store::meta::CredentialRef> {
    let mut refs: Vec<_> = all
        .endpoints
        .iter()
        .filter_map(|e| e.key_ref.clone())
        .collect();
    let meta = device
        .and_then(|d| env.sessions().dir_of(d))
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
    device: Option<&str>,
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
    /// The device for the port functions: `None` when the conversation has none.
    fn device(&self) -> Option<&str> {
        (self.device != NO_DEVICE).then_some(self.device.as_str())
    }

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
        chat_log::redact_turn(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            &self.inner,
            raw,
        )
        .map_err(|r| RedactError(r.code().to_owned()))
    }
}

struct AppPort {
    env: Arc<dyn Env>,
    ids: Ids,
    endpoint: Endpoint,
    redactor: LoggedRedactor,
    secrets: Vec<Zeroizing<String>>,
    /// What the read tools' own redactor is built from (same as `redactor`).
    config: RedactorConfig,
    map: Arc<CustomMap>,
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
                env.conversation(),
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
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            body,
            bytes,
            redaction_hits(body),
            &secrets,
        )
        .map_err(refusal_of)?;
        self.env.conversation().note_request(&RequestNote {
            device: &self.ids.device,
            endpoint_id: &self.ids.endpoint_id,
            model: &self.ids.model,
            body,
            now,
        });
        Ok(())
    }

    fn record_response(&self, body: &serde_json::Value, usage: Option<&serde_json::Value>) {
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        // A chat log that cannot be written only warns (DESIGN.md 4.13).
        let _ = chat_log::record_response(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            body,
            usage,
            &secrets,
        );
    }

    fn record_tool(&self, call_id: &str, content: &str, is_error: bool) {
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        let body = serde_json::json!({
            "call_id": call_id,
            "content": content,
            "is_error": is_error,
        });
        chat_log::record_tool(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            &body,
            &secrets,
        );
    }

    fn tool_env(&self, cancel: Arc<AtomicBool>) -> Result<ToolEnv, Refusal> {
        let device = self.ids.device().ok_or(Refusal::Unavailable)?;
        let reader = Arc::new(AiReader::new(EnvSource(self.env.clone())));
        let (config, map) = (self.config.clone(), self.map.clone());
        let secrets = self.secrets.clone();
        tool_env(device, reader, secrets, config, map, cancel).map_err(|_| Refusal::Redaction)
    }

    fn record_error(&self, error: &LlmError) {
        let now = OffsetDateTime::now_utc();
        chat_log::record_error(self.env.conversation(), &self.ids.ctx(), now, error);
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

    fn config_for(&self, device: Option<&str>) -> Result<RedactorConfig, Refusal> {
        // No device: default categories and no custom words (DESIGN.md 4.9.13).
        let Some(device) = device else {
            return Ok(RedactorConfig {
                disabled: Default::default(),
                custom_words: Vec::new(),
            });
        };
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

    fn map_for(&self, device: Option<&str>) -> Arc<CustomMap> {
        lock(&self.words)
            .entry(device.unwrap_or(NO_DEVICE).to_owned())
            .or_default()
            .clone()
    }
}

/// Redaction that cannot be set up is the same as redaction that failed: the
/// reason is written to the audit log and nothing is sent.
fn refuse(env: &dyn Env, ids: &Ids) -> Refusal {
    let now = OffsetDateTime::now_utc();
    refusal_of(chat_log::refuse_redaction(
        env.conversation(),
        &ids.ctx(),
        now,
    ))
}

impl Outbound for AppOutbound {
    fn begin_turn(&self, ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
        let ids = Ids {
            device: ctx.device.clone().unwrap_or_default(),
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
        let config = self.config_for(ids.device())?;
        let secrets =
            load_secrets(env, ids.device(), &loaded.endpoints).map_err(|_| refuse(env, &ids))?;
        let source = Preloaded(secrets.clone());
        let map = self.map_for(ids.device());
        let built = build_redactor(&source, config.clone(), map.clone());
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
            config,
            map,
        }))
    }

    fn resume_redactor(&self) -> Result<Box<dyn Redactor>, Refusal> {
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| Refusal::Unavailable)?;
        let secrets = load_secrets(env, None, &loaded.endpoints).map_err(|_| Refusal::Redaction)?;
        let built = build_redactor(
            &Preloaded(secrets),
            self.config_for(None)?,
            self.map_for(None),
        );
        Ok(Box::new(built.map_err(|_| Refusal::Redaction)?))
    }

    fn context(&self, device: Option<&str>) -> Option<ContextInfo> {
        let device = device?;
        let snapshot = self.env.catalog().snapshot_of(device).ok();
        let connections = self
            .env
            .sessions()
            .dir_of(device)
            .and_then(|d| serux_store::meta::read_meta(&d).ok());
        Some(ContextInfo {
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
        })
    }

    fn read_ref(&self, device: Option<&str>, reference: &Reference) -> Result<String, RefError> {
        let (device, text) = self.read_ref_text(device, reference)?;
        self.env.conversation().stage_device(&device);
        Ok(text)
    }
}

/// The user message a send would carry, after redaction, and its size in bytes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PreviewText {
    pub text: String,
    pub bytes: usize,
}

/// Why there is nothing to preview. Fixed codes: never the text, never a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewError {
    /// Redaction could not run or failed: the send would be refused (RL-08).
    Redaction,
    /// A card, the endpoint list or the device could not be read.
    Unavailable,
}

impl AppOutbound {
    /// The redacted message of a send, built by the code the turn uses
    /// (`prompt::redacted_user_text`), without the audit, consent or
    /// conversation side of a turn.
    pub fn preview(
        &self,
        last_context: Option<&str>,
        device: Option<&str>,
        text: &str,
        refs: &[Reference],
    ) -> Result<PreviewText, PreviewError> {
        let redactor = self.preview_redactor(device)?;
        let mut resolved = Vec::new();
        for reference in refs {
            let (_, body) = self
                .read_ref_text(device, reference)
                .map_err(|_| PreviewError::Unavailable)?;
            resolved.push(ResolvedRef {
                reference: reference.clone(),
                text: body,
            });
        }
        let block = self.context(device).map(|i| prompt::context_block(&i));
        let context = prompt::context_to_send(block, last_context);
        let redacted = prompt::redacted_user_text(&redactor, context.as_deref(), text, &resolved)
            .map_err(|_| PreviewError::Redaction)?;
        Ok(PreviewText {
            text: redacted.as_str().to_owned(),
            bytes: redacted.as_str().len(),
        })
    }

    /// The redactor a turn for `device` would use, without logging a failure
    /// as `llm.error`: nothing was going to be sent.
    fn preview_redactor(&self, device: Option<&str>) -> Result<TextRedactor, PreviewError> {
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| PreviewError::Unavailable)?;
        if loaded.problem.is_some() {
            return Err(PreviewError::Unavailable);
        }
        let config = self
            .config_for(device)
            .map_err(|_| PreviewError::Unavailable)?;
        let secrets =
            load_secrets(env, device, &loaded.endpoints).map_err(|_| PreviewError::Redaction)?;
        let inner = build_redactor(&Preloaded(secrets), config, self.map_for(device))
            .map_err(|_| PreviewError::Redaction)?;
        #[cfg(test)]
        let inner = match env.redactor_fault() {
            Some(fault) => inner.with_fault(fault),
            None => inner,
        };
        Ok(inner)
    }

    /// The numbered lines of a card and the device they were read for. Reads
    /// only: staging the device for the request is the sender's business.
    fn read_ref_text(
        &self,
        device: Option<&str>,
        reference: &Reference,
    ) -> Result<(String, String), RefError> {
        // The card's own device wins; an older caller sends none. The id is only
        // a key into the profiles and the open sessions, never joined into a path.
        let device = reference
            .device
            .as_deref()
            .or(device)
            .ok_or(RefError::Unavailable)?;
        self.env
            .catalog()
            .snapshot_of(device)
            .map_err(|_| RefError::Unavailable)?;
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
        Ok((device.to_owned(), numbered.collect::<Vec<_>>().join("\n")))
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

/// The endpoint to use: what the conversation chose, else what the device remembers, else
/// the default. A choice that names an endpoint which is gone (deleted, or made again
/// under another id) is passed over and the next one is tried, so a stale id left in a
/// device profile or an open conversation never leaves the person with no endpoint.
fn chosen<'a>(
    all: &'a Endpoints,
    wanted: Option<&str>,
    device: Option<&EndpointId>,
) -> Option<&'a Endpoint> {
    let find = |id: &str| all.endpoints.iter().find(|e| e.id.as_str() == id);
    wanted
        .and_then(find)
        .or_else(|| device.and_then(|d| find(d.as_str())))
        .or_else(|| all.default.as_ref().and_then(|d| find(d.as_str())))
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
    fn resolve(
        &self,
        device: Option<&str>,
        wanted: Option<&str>,
    ) -> Result<Resolved, ResolveError> {
        let home = self.env.home();
        let loaded = endpoints::load(home).map_err(|_| ResolveError::Unusable)?;
        if loaded.problem.is_some() {
            return Err(ResolveError::Unusable);
        }
        let all = loaded.endpoints;
        let own = device
            .and_then(|d| self.env.catalog().device(d).ok())
            .and_then(|d| d.endpoint);
        let e = chosen(&all, wanted, own.as_ref()).ok_or(ResolveError::NoEndpoint)?;
        let mode = mode_in(home);
        let (adapter, protocol, context_tokens) =
            adapter_for(e, mode).map_err(|_| ResolveError::Unusable)?;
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
            // `tools = "no"` marks an analysis-only endpoint (F-LLM-03).
            tools: e.tools != endpoints::ToolSupport::No,
        })
    }
}

// ---- state and commands ----------------------------------------------------

struct ChannelSink(Channel<AiEvent>);

impl EventSink for ChannelSink {
    fn send(&self, event: &AiEvent) -> bool {
        self.0.send(event.clone()).is_ok()
    }
    fn id(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

/// The one conversation of the running app.
pub struct AiState {
    conversation: Conversation,
    /// The same outbound the conversation sends through: the preview must share
    /// its custom word numbering to show the bytes that would go out.
    outbound: Arc<AppOutbound>,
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
        outbound: Arc<AppOutbound>,
        providers: Arc<dyn Providers>,
    ) -> Self {
        let sink = Arc::new(AppSink::new(env));
        Self {
            conversation: Conversation::new(handle, outbound.clone(), providers, sink),
            outbound,
        }
    }

    /// What the next message would carry, redacted (F-CTX-04). Sends nothing,
    /// writes no audit event, asks no consent, touches no conversation file.
    /// Blocking (credential store, record file).
    pub fn preview(
        &self,
        device: Option<&str>,
        text: &str,
        refs: &[Reference],
    ) -> Result<PreviewText, PreviewError> {
        let last = self.conversation.last_context();
        self.outbound.preview(last.as_deref(), device, text, refs)
    }

    /// The pieces a command needs to run `preview` on a blocking thread.
    fn preview_parts(&self) -> (Arc<AppOutbound>, Option<String>) {
        (self.outbound.clone(), self.conversation.last_context())
    }

    /// The conversation. It does not depend on connections or sessions: a
    /// closed connection or a new session changes nothing here (AC-89).
    pub fn conversation(&self) -> Conversation {
        self.conversation.clone()
    }

    /// The window's answer to `NeedConsent` (DESIGN.md 4.9.9). The device and
    /// the endpoint come from the question the turn asked, never from the
    /// window: the person may have switched tab since the dialog opened. An id
    /// that is not the waiting question's is refused and records nothing. The
    /// answer is stored first (audit before the profile, RL-10); then the
    /// turn goes on or ends as declined. One that cannot be stored ends the
    /// turn without sending anything.
    pub fn answer_consent(
        &self,
        catalog: &CatalogState,
        consent: &Consent,
        sink: &dyn crate::consent::AuditSink,
        request_id: &str,
        allow: bool,
        now: OffsetDateTime,
    ) -> Result<Answer, CatalogError> {
        let target = self
            .conversation
            .pending_consent(request_id)
            .map_err(refused_consent)?;
        let endpoint = EndpointId::new(&target.endpoint_id)
            .map_err(|e| CatalogError::new(format!("invalid endpoint id: {e}")))?;
        let device = target.device.as_deref().unwrap_or(NO_DEVICE);
        match consent.answer(catalog, sink, device, &endpoint, allow, now) {
            Ok(answer) => {
                let _ = self
                    .conversation
                    .consent(request_id, answer == Answer::Send);
                Ok(answer)
            }
            Err(e) => {
                let _ = self.conversation.consent(request_id, false);
                Err(e.into())
            }
        }
    }
}

fn refused_consent(e: OpError) -> CatalogError {
    CatalogError::new(match e {
        OpError::StaleConsent => "this consent question is no longer the current one",
        _ => "no consent question is waiting",
    })
}

mod commands {
    use super::*;
    use tauri::State;

    // The window may still pass a `device` to the commands that no longer take
    // one: Tauri ignores arguments a command does not declare.

    /// The snapshot of the conversation, and the channel its events go to.
    /// The window calls `ai_detach` with the channel's id when it unmounts.
    #[tauri::command]
    pub fn ai_attach(on_event: Channel<AiEvent>, ai: State<'_, AiState>) -> Snapshot {
        ai.conversation().attach(Box::new(ChannelSink(on_event)))
    }

    /// Stop sending events to a channel the window no longer reads (T72).
    #[tauri::command]
    pub fn ai_detach(channel_id: u32, ai: State<'_, AiState>) {
        ai.conversation().detach(channel_id);
    }

    /// `device` is the device of the current tab, if there is one.
    #[tauri::command]
    pub fn ai_send(
        device: Option<String>,
        text: String,
        refs: Vec<Reference>,
        confirm_large: bool,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        let device = device.filter(|d| !d.is_empty());
        ai.conversation().send(text, refs, device, confirm_large)
    }

    /// What the next `ai_send` with the same arguments would carry, redacted.
    /// Sends nothing and records nothing (F-CTX-04, RL-08).
    #[tauri::command]
    pub async fn ai_preview(
        device: Option<String>,
        text: String,
        refs: Vec<Reference>,
        ai: State<'_, AiState>,
    ) -> Result<PreviewText, PreviewError> {
        let device = device.filter(|d| !d.is_empty());
        let (outbound, last) = ai.preview_parts();
        tauri::async_runtime::spawn_blocking(move || {
            outbound.preview(last.as_deref(), device.as_deref(), &text, &refs)
        })
        .await
        .map_err(|_| PreviewError::Unavailable)?
    }

    #[tauri::command]
    pub fn ai_stop(ai: State<'_, AiState>) {
        ai.conversation().stop();
    }

    #[tauri::command]
    pub fn ai_retry(ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.conversation().retry()
    }

    #[tauri::command]
    pub fn ai_continue(ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.conversation().continue_steps()
    }

    #[tauri::command]
    pub fn ai_switch_endpoint(endpoint_id: String, ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.conversation().switch_endpoint(&endpoint_id)
    }

    #[tauri::command]
    pub fn ai_new(ai: State<'_, AiState>) {
        ai.conversation().new_chat();
    }
}

pub use commands::*;

#[cfg(test)]
#[path = "ai_commands_tests.rs"]
mod tests;
