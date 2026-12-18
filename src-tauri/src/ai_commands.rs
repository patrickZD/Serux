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
    EventSink, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved, TurnCtx,
    TurnPort,
};
use serux_agent::prompt::{self, ConnectionInfo, ContextInfo, ResolvedRef};
use serux_agent::redact::{build_redactor, CustomMap, RedactorConfig, RedactorSource};
use serux_agent::tools::ToolEnv;
use serux_agent::{
    AiEvent, Card, Conversation, EndpointRef, OpError, Phase, Reference, Snapshot, TextRedactor,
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

use crate::ai_approve::{Approvals, RefuseAll};
use crate::ai_exec::AiExec;

use crate::ai_reader::{tool_env, AiReader, AppPdfReader, AttachTools, EnvSource};
use crate::audit_queue::{AuditQueue, AuditSink, QueueError, NO_DEVICE};
use crate::catalog::CatalogState;
use crate::chat_log;
use crate::checkpoint_state::ActionObserver;
use crate::conversation_hub::{ChatHandle, ConversationHub, Key, KeyError, Tab, GENERAL_OWNER};
use crate::conversation_sink::{ConversationFiles, RequestNote};
use crate::device_session::DeviceSessions;
use crate::egress::mode_in;
use crate::endpoint_runtime::{
    anthropic_config, openai_config, ModelEgress, VaultKeys, IDLE_TIMEOUT,
};

/// Context size assumed for an Anthropic endpoint (the design only fixes the
/// OpenAI-compatible default). Smaller than the real models' size, so the
/// "context is getting full" notice comes early rather than late.
const ANTHROPIC_CONTEXT_TOKENS: u64 = 200_000;
/// Screen rows of one reference card, at most (DESIGN.md 4.14.7).
const MAX_REF_LINES: usize = 500;

/// Everything the app side needs, behind one door, so tests can give it a
/// temporary home and an in-memory credential store.
pub trait Env: Send + Sync + 'static {
    fn home(&self) -> &Path;
    fn catalog(&self) -> &CatalogState;
    fn audit_queue(&self) -> &AuditQueue;
    fn sessions(&self) -> &DeviceSessions;
    /// The files of the active conversation (audit, `chat.jsonl`, `meta.json`).
    fn conversation(&self) -> &ConversationFiles;
    /// The permission modes the person switched to. One book for the app, so
    /// several conversations' files can share it (ADR-0062).
    fn modes(&self) -> &crate::mode_state::ModeBook;
    /// The connection id this environment's conversation is bound to; `None`
    /// for the general conversation (ADR-0062).
    fn bound_connection(&self) -> Option<String> {
        None
    }
    /// The connections the person linked to this conversation with `@`
    /// (ADR-0069), on top of the bound one. Only the person changes them.
    fn linked_connections(&self) -> Vec<String> {
        Vec::new()
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError>;
    /// The open terminals (serial ports and the shell of an SSH connection). An
    /// environment without them cannot run a command (T137).
    fn terminals(&self) -> Option<&crate::terminal::Sessions> {
        None
    }
    /// The open SSH connections, to run a command on an exec channel (T137).
    fn ssh(&self) -> Option<&crate::ssh_commands::SshConnections> {
        None
    }
    /// Where a serial login of `device` gets its user and password: the saved one
    /// the model named, or the person at the secure input box (ADR-0051). `None`
    /// where there is no credential store to ask, so `login` is unavailable.
    fn login_source(
        &self,
        _device: &str,
        _connection: &str,
        _credential_ref: &str,
    ) -> Option<Box<dyn crate::serial_login::LoginSource>> {
        None
    }
    /// Where the password for a `sudo` prompt on `connection` of `device` comes from: the
    /// one saved login password, or the person at the secure input box (ADR-0058 D3).
    /// `None` where there is no credential store to ask; a `sudo` command then runs
    /// without a password source and waits for its timeout.
    fn sudo_secret(
        &self,
        _device: &str,
        _connection: &str,
    ) -> Option<crate::sudo_secret::SudoSecret> {
        None
    }
    /// How long a command waits for a half-typed line to be finished or cleared
    /// (DESIGN.md 4.6.3). Tests shorten it.
    fn dirty_wait(&self) -> std::time::Duration {
        std::time::Duration::from_secs(serux_agent::tools::DIRTY_WAIT_S)
    }
    /// Makes the redactor fail on purpose (AC-71). Tests only.
    /// The Skill directories: `<SERUX_HOME>/skills/` and the bundled
    /// `knowledge/skills/` (DESIGN.md 4.9.5). An environment without them has no
    /// Skills.
    fn skills(&self) -> Option<&serux_agent::skills::SkillScanner> {
        None
    }
    /// The inline chat runs read-only (R0) commands only (DESIGN.md 4.9.17 (c)).
    fn r0_only(&self) -> bool {
        false
    }
    /// Where the output of an exec action is copied for the mirror strip (DESIGN.md 3.1.20).
    /// `None` means nothing is shown; the action and its record are the same either way.
    fn mirror(&self) -> Option<&crate::exec_mirror::MirrorFeed> {
        None
    }
    #[cfg(test)]
    fn redactor_fault(&self) -> Option<serux_agent::redact::FaultSwitch> {
        None
    }
}

/// `Env` backed by the running Tauri app.
pub struct TauriEnv {
    app: tauri::AppHandle,
    home: std::path::PathBuf,
    skills: serux_agent::skills::SkillScanner,
}

impl TauriEnv {
    pub fn new(app: tauri::AppHandle, home: std::path::PathBuf) -> Self {
        let skills = serux_agent::skills::SkillScanner::new(crate::skill_roots::roots(&app, &home));
        Self { app, home, skills }
    }
}

impl Env for TauriEnv {
    fn home(&self) -> &Path {
        &self.home
    }
    fn skills(&self) -> Option<&serux_agent::skills::SkillScanner> {
        Some(&self.skills)
    }
    fn catalog(&self) -> &CatalogState {
        use tauri::Manager;
        self.app.state::<CatalogState>().inner()
    }
    fn audit_queue(&self) -> &AuditQueue {
        use tauri::Manager;
        self.app.state::<AuditQueue>().inner()
    }
    fn sessions(&self) -> &DeviceSessions {
        use tauri::Manager;
        self.app.state::<Arc<DeviceSessions>>().inner()
    }
    fn conversation(&self) -> &ConversationFiles {
        use tauri::Manager;
        self.app.state::<Arc<ConversationFiles>>().inner()
    }
    fn modes(&self) -> &crate::mode_state::ModeBook {
        use tauri::Manager;
        self.app.state::<Arc<crate::mode_state::ModeBook>>().inner()
    }
    fn mirror(&self) -> Option<&crate::exec_mirror::MirrorFeed> {
        use tauri::Manager;
        Some(
            self.app
                .state::<Arc<crate::exec_mirror::MirrorFeed>>()
                .inner(),
        )
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        CredentialVault::os()
    }
    fn terminals(&self) -> Option<&crate::terminal::Sessions> {
        use tauri::Manager;
        Some(self.app.state::<crate::terminal::Sessions>().inner())
    }
    fn ssh(&self) -> Option<&crate::ssh_commands::SshConnections> {
        use tauri::Manager;
        Some(
            self.app
                .state::<crate::ssh_commands::SshConnections>()
                .inner(),
        )
    }
    fn login_source(
        &self,
        device: &str,
        connection: &str,
        credential_ref: &str,
    ) -> Option<Box<dyn crate::serial_login::LoginSource>> {
        use tauri::{Emitter, Manager};
        let device = serux_types::ids::DeviceId::new(device).ok()?;
        let store = crate::ssh_password::system_store()?;
        let prompts = Arc::clone(self.app.state::<Arc<crate::ssh_prompt::Prompts>>().inner());
        let app = self.app.clone();
        let emit: crate::serial_login::Emit = Arc::new(move |event| {
            let _ = app.emit(crate::ssh_prompt::PROMPT_EVENT, event);
        });
        let (save_app, save_store, save_device) =
            (self.app.clone(), Arc::clone(&store), device.clone());
        let save: crate::serial_login::SaveLogin = Arc::new(move |target, password| {
            let catalog = save_app.state::<CatalogState>();
            crate::serial_login::save_login(&catalog, &*save_store, &save_device, target, password)
        });
        Some(Box::new(crate::serial_login::AppLoginSecrets::new(
            Arc::new(crate::serial_login::AppCatalog(self.app.clone())),
            store,
            prompts,
            emit,
            device,
            connection,
            Some(credential_ref.to_owned()),
            save,
        )))
    }
    fn sudo_secret(
        &self,
        device: &str,
        connection: &str,
    ) -> Option<crate::sudo_secret::SudoSecret> {
        use tauri::{Emitter, Manager};
        let device = serux_types::ids::DeviceId::new(device).ok()?;
        let store = crate::ssh_password::system_store()?;
        let prompts = Arc::clone(self.app.state::<Arc<crate::ssh_prompt::Prompts>>().inner());
        let app = self.app.clone();
        let emit: crate::serial_login::Emit = Arc::new(move |event| {
            let _ = app.emit(crate::ssh_prompt::PROMPT_EVENT, event);
        });
        Some(crate::sudo_secret::SudoSecret::new(
            Arc::new(crate::serial_login::AppCatalog(self.app.clone())),
            store,
            prompts,
            emit,
            device,
            connection,
        ))
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- credentials -----------------------------------------------------------

/// Hands the redactor the values it must find: this device's credentials (from
/// the connections of its session) and every endpoint key. Read at the start of
/// each turn and dropped, zeroed, with the redactor (ADR-0043 D-P).
pub(crate) struct Preloaded(pub(crate) Vec<Zeroizing<String>>);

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
    // The passwords saved for serial logins of this device (ADR-0051): a console
    // that echoed one must not show it to the model.
    if let Some(device) = device {
        refs.extend(crate::serial_login::device_login_refs(
            env.catalog(),
            device,
        ));
    }
    refs
}

/// Read every credential value. A value that is not stored is skipped; a store
/// that cannot be read means nothing is sent (RL-08). A message that quotes a
/// local terminal also gets every saved SSH password of every device
/// (ADR-0049 Q1, ADR-0050 S8): a quote may hold one, and it has no device to
/// narrow them down. Without a quote they are not read.
pub(crate) fn load_secrets(
    env: &dyn Env,
    device: Option<&str>,
    all: &Endpoints,
    quotes: bool,
) -> Result<Vec<Zeroizing<String>>, CredentialError> {
    let refs = secret_refs(env, device, all);
    let saved = quotes && !env.catalog().all_ssh_passwords().is_empty();
    if refs.is_empty() && !saved {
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
    if saved {
        out.extend(crate::ssh_password::all_saved_passwords(
            env.catalog(),
            &vault,
        )?);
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
            purpose: "turn",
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
    redactor: LoggedRedactor,
    secrets: Vec<Zeroizing<String>>,
    /// What the read tools' own redactor is built from (same as `redactor`).
    config: RedactorConfig,
    map: Arc<CustomMap>,
    /// What the web tools used in this turn; the whole turn shares it.
    web_turn: Arc<serux_agent::web::WebTurn>,
    approvals: Arc<dyn Approvals>,
    /// The files the FAE attached (ADR-0064).
    registry: Arc<serux_store::attach::AttachRegistry>,
    /// The tab whose files this turn may read (`AppOutbound::owner`).
    owner: String,
    /// The conversation this turn belongs to: a file is audited once in each.
    conversation: String,
    /// The turn of a `/aside` question: nothing goes to `chat.jsonl` or `meta.json`
    /// and `side_question.asked` stands in for `llm.request` (DESIGN.md 4.9.17 (f)).
    aside: bool,
    /// The model of this turn takes images; `read_pdf` draws pages only then.
    vision: bool,
    /// The PDF passwords given in this turn; dropped, and so zeroed, with it.
    pdf_passwords: Arc<crate::ai_reader::PdfPasswords>,
}

impl AppPort {
    /// The request of a side question: `side_question.asked` first, no `out`
    /// line, no change of `meta.json`. A credential value the redactor missed
    /// still stops it (RL-03, RL-08).
    fn start_side_request(
        &self,
        body: &serde_json::Value,
        secrets: &[&str],
        now: OffsetDateTime,
    ) -> Result<(), Refusal> {
        if serux_store::chat::holds_secret(body, secrets) {
            return Err(Refusal::Credential);
        }
        chat_log::side_question_asked(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            &self.conversation,
            question_chars(body),
        )
        .map_err(refusal_of)
    }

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

/// The characters of the user text in a request body: the size of the
/// question, which is all `side_question.asked` says about it. A request that
/// only carries tool results has none.
fn question_chars(body: &serde_json::Value) -> usize {
    body["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["role"] == "user")
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .map(|t| t.chars().count())
        .sum()
}

impl TurnPort for AppPort {
    fn redactor(&self) -> &dyn Redactor {
        &self.redactor
    }

    fn flush_queued(&self) -> Result<(), Refusal> {
        let env = &self.env;
        env.audit_queue()
            .flush(env.conversation())
            .map_err(|e| match e {
                QueueError::Audit => Refusal::Audit,
                QueueError::Catalog(_) => Refusal::Unavailable,
            })
    }

    fn start_request(&self, body: &serde_json::Value, bytes: usize) -> Result<(), Refusal> {
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        if self.aside {
            return self.start_side_request(body, &secrets, now);
        }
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

    fn audit_attachments(
        &self,
        files: &[serux_agent::file_ref::AttachHead],
    ) -> Result<(), Refusal> {
        let now = OffsetDateTime::now_utc();
        for file in files {
            if !self.registry.first_audit(&file.id, &self.conversation) {
                continue;
            }
            let written = chat_log::attachment_added(
                self.env.conversation(),
                &self.ids.ctx(),
                now,
                &file.id,
                &file.name,
                file.bytes,
                file.lines,
            );
            if let Err(refusal) = written {
                // Not written: the next send of this file writes it.
                self.registry.forget_audit(&file.id, &self.conversation);
                return Err(refusal_of(refusal));
            }
        }
        Ok(())
    }

    fn audit_images(&self, images: &[serux_llm::ImageBlock]) -> Result<(), Refusal> {
        let now = OffsetDateTime::now_utc();
        for image in images {
            let facts = chat_log::ImageFacts {
                id: &image.id,
                name: &image.name,
                media_type: &image.media_type,
                bytes: image.bytes,
                sha256: &image.sha256,
            };
            let ctx = self.ids.ctx();
            if self.registry.first_audit(&image.id, &self.conversation) {
                let added = chat_log::image_added(self.env.conversation(), &ctx, now, &facts);
                if let Err(refusal) = added {
                    // Not written: the next send of this image writes it.
                    self.registry.forget_audit(&image.id, &self.conversation);
                    return Err(refusal_of(refusal));
                }
            }
            chat_log::image_sent(self.env.conversation(), &ctx, now, &facts).map_err(refusal_of)?;
        }
        Ok(())
    }

    fn record_response(
        &self,
        body: &serde_json::Value,
        usage: Option<&serde_json::Value>,
    ) -> Option<u64> {
        if self.aside {
            return None;
        }
        let secrets = self.secret_strs();
        let now = OffsetDateTime::now_utc();
        // A chat log that cannot be written only warns (DESIGN.md 4.13).
        let written = chat_log::record_response(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            body,
            usage,
            &secrets,
        );
        // The line number keys the rating of this answer (T159).
        written
            .ok()
            .and_then(|()| self.env.conversation().take_in_seq())
    }

    fn skill_catalog(&self) -> Arc<serux_agent::skills::SkillCatalog> {
        skills_of(&*self.env)
    }

    fn audit_todo_updated(&self, counts: &serux_agent::ports::TodoCounts) -> Result<(), Refusal> {
        let now = OffsetDateTime::now_utc();
        chat_log::todo_updated(
            self.env.conversation(),
            &self.ids.ctx(),
            now,
            &self.conversation,
            counts,
        )
        .map_err(refusal_of)
    }

    fn audit_skill_loaded(&self, loaded: &serux_agent::ports::SkillLoaded) -> Result<(), Refusal> {
        let facts = chat_log::SkillFacts {
            conversation: &self.conversation,
            name: &loaded.name,
            version: loaded.version.as_deref(),
            source: loaded.source,
            file: &loaded.file,
            content: loaded.content.as_bytes(),
            via: loaded.via,
        };
        let now = OffsetDateTime::now_utc();
        chat_log::skill_loaded(self.env.conversation(), &self.ids.ctx(), now, &facts)
            .map_err(refusal_of)
    }

    fn record_tool(&self, call_id: &str, content: &str, is_error: bool) {
        if self.aside {
            return;
        }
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

    fn record_pdf_images(&self, call_id: &str, images: &[serux_llm::ImageBlock]) {
        if self.aside {
            return;
        }
        chat_log::record_pdf_images(
            self.env.conversation(),
            &self.ids.ctx(),
            OffsetDateTime::now_utc(),
            call_id,
            images,
        );
    }

    fn tool_env(&self, cancel: Arc<AtomicBool>) -> Result<ToolEnv, Refusal> {
        let device = self.ids.device().ok_or(Refusal::Unavailable)?;
        let reader = Arc::new(AiReader::new(EnvSource(self.env.clone())));
        let (config, map) = (self.config.clone(), self.map.clone());
        let secrets = self.secrets.clone();
        let mut tools = tool_env(device, reader, secrets, config, map, cancel)
            .map_err(|_| Refusal::Redaction)?;
        // The execution tools share this turn's redactor, so what a command
        // printed is redacted the same way as everything else (RL-08).
        let exec = AiExec::new(
            self.env.clone(),
            tools.redactor.clone(),
            self.approvals.clone(),
        );
        tools.actions = Some(Arc::new(exec));
        tools.attachments = Some(Arc::new(AttachTools::new(
            self.registry.clone(),
            &self.owner,
        )));
        // `pdf.read` is written from the reader itself, before the text goes
        // back (RL-10); the payload carries this turn's endpoint and model.
        let audit_env = self.env.clone();
        let audit_conversation = self.conversation.clone();
        let audit_ids = (
            self.ids.device.clone(),
            self.ids.endpoint_id.clone(),
            self.ids.model.clone(),
            self.ids.turn,
            self.ids.prompt_version,
        );
        let audit = Arc::new(move |facts: &serux_agent::tools::PdfAuditFacts| -> bool {
            let (device, endpoint_id, model, turn, prompt_version) = &audit_ids;
            let ctx = chat_log::TurnCtx {
                device,
                endpoint_id,
                model,
                turn: *turn,
                prompt_version,
                purpose: "turn",
            };
            chat_log::pdf_read(
                audit_env.conversation(),
                &ctx,
                OffsetDateTime::now_utc(),
                &audit_conversation,
                facts,
            )
            .is_ok()
        });
        tools.pdf_reader = Some(Arc::new(AppPdfReader::new(
            self.registry.clone(),
            &self.owner,
            audit,
            self.pdf_passwords.clone(),
        )));
        Ok(tools)
    }

    fn vision(&self) -> bool {
        self.vision
    }

    fn web_env(&self, cancel: Arc<AtomicBool>) -> Result<serux_agent::web::WebEnv, Refusal> {
        let inputs = crate::web_runtime::WebInputs {
            env: self.env.clone(),
            device: self.ids.device().map(str::to_owned),
            origin: self.aside.then_some("aside"),
            secrets: self.secrets.clone(),
            config: self.config.clone(),
            map: self.map.clone(),
            turn: self.web_turn.clone(),
            cancel,
        };
        crate::web_runtime::build_web_env(inputs)
    }

    fn web_decision(&self, decision: serux_agent::ports::WebDecision) -> Result<(), Refusal> {
        crate::web_runtime::remember(&*self.env, self.ids.device(), decision)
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
    /// Where the approval card of a command goes. Until the card exists (T139)
    /// it is `RefuseAll`: a command that needs the person is refused.
    approvals: Arc<dyn Approvals>,
    /// The files the FAE attached while the app runs (ADR-0064). One registry
    /// for all tabs; each file belongs to the tab named by `owner`.
    registry: Arc<serux_store::attach::AttachRegistry>,
    /// The owner key of this tab's files (DESIGN.md 3.6): the tab key, or
    /// `GENERAL_OWNER` for the general conversation.
    owner: String,
    /// Its turns are `/aside` questions (DESIGN.md 4.9.17 (f)).
    aside: bool,
}

impl AppOutbound {
    pub fn new(env: Arc<dyn Env>) -> Self {
        Self {
            env,
            words: Mutex::new(HashMap::new()),
            approvals: Arc::new(RefuseAll),
            registry: Arc::new(serux_store::attach::AttachRegistry::new()),
            owner: GENERAL_OWNER.to_owned(),
            aside: false,
        }
    }

    /// A copy for a side question: the same env, desk and registry, with the
    /// side-question behaviour. The cards it could show are refused, as it
    /// offers no tool that needs one.
    pub(crate) fn aside_copy(&self) -> Self {
        Self {
            env: self.env.clone(),
            words: Mutex::new(HashMap::new()),
            approvals: Arc::new(RefuseAll),
            registry: self.registry.clone(),
            owner: self.owner.clone(),
            aside: true,
        }
    }

    /// Its turns are side questions: they write no `chat.jsonl` line and no
    /// `meta.json`, and audit `side_question.asked` before each request.
    pub fn for_aside(mut self) -> Self {
        self.aside = true;
        self
    }

    /// The files this outbound's turns may read belong to `owner`, a tab key.
    pub fn with_owner(mut self, owner: &str) -> Self {
        self.owner = owner.to_owned();
        self
    }

    /// The owner key of this tab's attached files.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The attachment registry, shared with the commands and the drop handler.
    pub fn registry(&self) -> Arc<serux_store::attach::AttachRegistry> {
        self.registry.clone()
    }

    /// Use `registry` instead of a private one, so tabs share their attachments.
    pub fn with_registry(mut self, registry: Arc<serux_store::attach::AttachRegistry>) -> Self {
        self.registry = registry;
        self
    }

    /// The same, with `approvals` answering the cards of this app's commands.
    pub fn with_approvals(mut self, approvals: Arc<dyn Approvals>) -> Self {
        self.approvals = approvals;
        self
    }

    /// The approval desk this outbound shows cards on, for the outbound of
    /// another tab (ADR-0062).
    pub(crate) fn approvals(&self) -> Arc<dyn Approvals> {
        Arc::clone(&self.approvals)
    }

    /// The executor for the click on a suggestion (T141): the redactor of the
    /// device and the cards of this app. `None` when the redactor cannot be made.
    pub(crate) fn click_exec(&self, device: &str) -> Option<Arc<AiExec>> {
        let redactor = self.preview_redactor(Some(device), false).ok()?;
        Some(Arc::new(AiExec::new(
            self.env.clone(),
            Arc::new(redactor),
            self.approvals.clone(),
        )))
    }

    /// The one place device settings would reach the redactor; the turn, the
    /// read tools, the web tools, the preview and resume all take it from here.
    /// DESIGN.md F-DEV-07, 4.11 (2026-11-24): every category is on and no
    /// custom words are used, with or without a device. The device's stored
    /// `redaction_off` and `custom_terms`, and its tags' words, stay on disk and
    /// are not read.
    fn config_for(&self, device: Option<&str>) -> Result<RedactorConfig, Refusal> {
        if let Some(device) = device {
            // A device that is not in the list still refuses the turn, as before.
            self.env
                .catalog()
                .device(device)
                .map_err(|_| Refusal::Unavailable)?;
        }
        Ok(RedactorConfig::default())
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

/// The Skills on disk now; none where the environment has no Skill directories.
fn skills_of(env: &dyn Env) -> Arc<serux_agent::skills::SkillCatalog> {
    env.skills().map(|s| s.catalog()).unwrap_or_default()
}

impl Outbound for AppOutbound {
    fn skill_catalog(&self) -> Arc<serux_agent::skills::SkillCatalog> {
        skills_of(&*self.env)
    }

    fn turn_started(&self) {
        let conv = self.env.conversation().active_id();
        self.env.sessions().actions().begin_turn(conv.as_deref());
    }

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
        // The endpoint may have been deleted since the turn started.
        let known = loaded
            .endpoints
            .endpoints
            .iter()
            .any(|e| e.id.as_str() == ids.endpoint_id);
        if !known {
            return Err(Refusal::Unavailable);
        }
        let config = self.config_for(ids.device())?;
        let secrets = load_secrets(env, ids.device(), &loaded.endpoints, ctx.quotes)
            .map_err(|_| refuse(env, &ids))?;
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
            redactor,
            secrets,
            config,
            map,
            web_turn: Arc::default(),
            approvals: self.approvals.clone(),
            registry: self.registry.clone(),
            owner: self.owner.clone(),
            conversation: ctx.conversation.clone(),
            aside: self.aside,
            vision: ctx.vision,
            pdf_passwords: Arc::default(),
        }))
    }

    fn resume_redactor(&self) -> Result<Box<dyn Redactor>, Refusal> {
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| Refusal::Unavailable)?;
        let secrets =
            load_secrets(env, None, &loaded.endpoints, false).map_err(|_| Refusal::Redaction)?;
        let built = build_redactor(
            &Preloaded(secrets),
            self.config_for(None)?,
            self.map_for(None),
        );
        Ok(Box::new(built.map_err(|_| Refusal::Redaction)?))
    }

    /// The device and its connections. A conversation bound to a tab names its
    /// own connection only (ADR-0062 B3), so a change of another connection
    /// leaves the block as it was and nothing is appended for it.
    fn context(&self, device: Option<&str>) -> Option<ContextInfo> {
        let device = device?;
        let snapshot = self.env.catalog().snapshot_of(device).ok();
        let connections = self
            .env
            .sessions()
            .dir_of(device)
            .and_then(|d| serux_store::meta::read_meta(&d).ok());
        let bound = self.env.bound_connection();
        let in_scope = |id: &str| bound.as_deref().is_none_or(|b| b == id);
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
                .filter(|c| in_scope(&c.id.to_string()))
                .map(|c| ConnectionInfo {
                    id: c.id.to_string(),
                    kind: match c.config {
                        ConnectionConfig::Serial { .. } => "serial",
                        ConnectionConfig::Ssh { .. } => "ssh",
                    }
                    .to_owned(),
                    // The live state is not kept anywhere this file may read.
                    state: None,
                    linked_device: None,
                })
                .chain(self.linked_context_rows())
                .collect(),
        })
    }

    fn read_ref(&self, device: Option<&str>, reference: &Reference) -> Result<String, RefError> {
        let (device, text) = self.read_ref_text(device, reference)?;
        self.env.conversation().stage_device(&device);
        Ok(text)
    }

    fn attachment_image(&self, id: &str) -> Result<serux_llm::ImageBlock, RefError> {
        let (info, data) = self
            .registry
            .image_base64(id, &self.owner)
            .map_err(|_| RefError::Unavailable)?;
        Ok(serux_llm::ImageBlock {
            id: info.token.clone(),
            name: info.name.clone(),
            media_type: info.media_type.to_owned(),
            bytes: info.bytes,
            sha256: info.sha256.clone(),
            tokens: info.tokens(),
            data: Arc::from(data),
        })
    }

    fn attachment_head(&self, id: &str) -> Result<serux_agent::file_ref::AttachHead, RefError> {
        let info = self
            .registry
            .info(id, &self.owner)
            .map_err(|_| RefError::Unavailable)?;
        Ok(serux_agent::file_ref::AttachHead {
            id: info.token,
            name: info.name,
            bytes: info.size,
            lines: info.lines,
            head: info.head,
        })
    }

    fn attachment_pdf_head(&self, id: &str) -> Result<serux_agent::file_ref::PdfHead, RefError> {
        let info = self
            .registry
            .pdf_info(id, &self.owner)
            .map_err(|_| RefError::Unavailable)?;
        Ok(serux_agent::file_ref::PdfHead {
            id: info.token,
            name: info.name,
            bytes: info.size,
            pages: info.pages,
            encrypted: info.encrypted,
        })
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
    /// An attached file that could not be read.
    Quote,
}

/// What a preview needs: the outbound, the last context block, what the model
/// was told about Skills, and the device.
type PreviewParts = (
    Arc<AppOutbound>,
    Option<String>,
    std::collections::BTreeMap<String, String>,
    Option<String>,
);

impl AppOutbound {
    /// The connections linked with `@` from other tabs, each with the device it
    /// belongs to, for `<serux_context>` (ADR-0069). Names only: no credential.
    fn linked_context_rows(&self) -> Vec<ConnectionInfo> {
        let models = self.env.sessions().models();
        self.env
            .linked_connections()
            .into_iter()
            .filter_map(|id| {
                let device = models.device_of(&id)?;
                let name = self
                    .env
                    .catalog()
                    .snapshot_of(&device)
                    .map(|s| s.name)
                    .unwrap_or(device);
                let kind = if self.env.ssh().is_some_and(|s| s.is_ssh(&id)) {
                    "ssh"
                } else {
                    "serial"
                };
                Some(ConnectionInfo {
                    id,
                    kind: kind.to_owned(),
                    state: None,
                    linked_device: Some(name),
                })
            })
            .collect()
    }

    /// The redacted message of a send, built by the code the turn uses
    /// (`prompt::redacted_user_text`), without the audit or
    /// conversation side of a turn.
    pub fn preview(
        &self,
        last_context: Option<&str>,
        device: Option<&str>,
        text: &str,
        refs: &[Card],
    ) -> Result<PreviewText, PreviewError> {
        let told = std::collections::BTreeMap::new();
        self.preview_with_skills(last_context, &told, device, text, refs)
    }

    /// `preview` for a conversation that has been told `told` about Skills
    /// already: the message carries the Skill lines the send will carry.
    pub fn preview_with_skills(
        &self,
        last_context: Option<&str>,
        told: &std::collections::BTreeMap<String, String>,
        device: Option<&str>,
        text: &str,
        refs: &[Card],
    ) -> Result<PreviewText, PreviewError> {
        let quotes = refs.iter().any(Card::is_quote);
        let redactor = self.preview_redactor(device, quotes)?;
        let mut resolved = Vec::new();
        for card in refs {
            resolved.push(match card {
                Card::Record(reference) => {
                    let (_, text) = self
                        .read_ref_text(device, reference)
                        .map_err(|_| PreviewError::Unavailable)?;
                    ResolvedRef::Record {
                        reference: reference.clone(),
                        text,
                    }
                }
                Card::File(file) => ResolvedRef::File(
                    self.attachment_head(&file.id)
                        .map_err(|_| PreviewError::Quote)?,
                ),
                // An image adds no text: the preview is of the redacted words.
                Card::Image(_) => continue,
                Card::Pdf(pdf) => ResolvedRef::Pdf(
                    self.attachment_pdf_head(&pdf.id)
                        .map_err(|_| PreviewError::Quote)?,
                ),
            });
        }
        let block = self.context(device).map(|i| prompt::context_block(&i));
        let context = prompt::context_to_send(block, last_context);
        let briefs = serux_agent::skill_context::briefs_of(&skills_of(&*self.env));
        let delta = serux_agent::skill_context::skills_delta(&briefs, told);
        let carried = serux_agent::skill_context::merge_skills(
            context,
            delta.as_ref().map(|d| d.text.as_str()),
        );
        let redacted = prompt::redacted_user_text(&redactor, carried.as_deref(), text, &resolved)
            .map_err(|_| PreviewError::Redaction)?;
        Ok(PreviewText {
            text: redacted.as_str().to_owned(),
            bytes: redacted.as_str().len(),
        })
    }

    /// The redactor a turn for `device` would use, without logging a failure
    /// as `llm.error`: nothing was going to be sent.
    fn preview_redactor(
        &self,
        device: Option<&str>,
        quotes: bool,
    ) -> Result<TextRedactor, PreviewError> {
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| PreviewError::Unavailable)?;
        if loaded.problem.is_some() {
            return Err(PreviewError::Unavailable);
        }
        let config = self
            .config_for(device)
            .map_err(|_| PreviewError::Unavailable)?;
        let secrets = load_secrets(env, device, &loaded.endpoints, quotes)
            .map_err(|_| PreviewError::Redaction)?;
        let inner = build_redactor(&Preloaded(secrets), config, self.map_for(device))
            .map_err(|_| PreviewError::Redaction)?;
        #[cfg(test)]
        let inner = match env.redactor_fault() {
            Some(fault) => inner.with_fault(fault),
            None => inner,
        };
        Ok(inner)
    }

    /// The redactor and the credential values of a Skill draft for `device`
    /// (DESIGN.md 4.9.7, ADR-0074 D11): the same redactor as a turn, built
    /// once for the draft request.
    pub(crate) fn draft_redactor(
        &self,
        device: Option<&str>,
    ) -> Result<(TextRedactor, Vec<Zeroizing<String>>), Refusal> {
        let env: &dyn Env = &*self.env;
        let loaded = endpoints::load(env.home()).map_err(|_| Refusal::Unavailable)?;
        if loaded.problem.is_some() {
            return Err(Refusal::Unavailable);
        }
        let config = self.config_for(device)?;
        let secrets =
            load_secrets(env, device, &loaded.endpoints, false).map_err(|_| Refusal::Redaction)?;
        let inner = build_redactor(&Preloaded(secrets.clone()), config, self.map_for(device))
            .map_err(|_| Refusal::Redaction)?;
        #[cfg(test)]
        let inner = match env.redactor_fault() {
            Some(fault) => inner.with_fault(fault),
            None => inner,
        };
        Ok((inner, secrets))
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
        // DESIGN.md 4.14.7: the card's record lines are read as the rows the
        // terminal showed, so a command typed key by key is one numbered row.
        let rows = serux_store::export_files::record_screen_window(
            self.env.home(),
            session,
            &reference.connection,
            reference.from_line,
            reference.from_line.saturating_add(reference.count),
            MAX_REF_LINES,
        )
        .map_err(|_| RefError::Unavailable)?;
        let numbered = rows
            .iter()
            .map(|row| format!("{}: {}", row.first, row.line.text));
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
            // Without an enabled search service the model must not see the web
            // tools (DESIGN.md 4.9.14). The conversation fixes this at its start.
            web_tools: crate::web_runtime::web_tools_on(home),
            vision: e.vision,
            max_output_tokens: e.max_output_tokens,
        })
    }
}

// ---- state and commands ----------------------------------------------------

/// The window's channel of one conversation (the side panel's or the inline chat's).
pub(crate) struct ChannelSink(pub(crate) Channel<AiEvent>);

impl EventSink for ChannelSink {
    fn send(&self, event: &AiEvent) -> bool {
        self.0.send(event.clone()).is_ok()
    }
    fn id(&self) -> Option<u32> {
        Some(self.0.id())
    }
}

/// One line of the list of a turn's actions, as the panel shows it (T142).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StopItem {
    /// `executed`, `not_executed` or `unknown`.
    pub group: &'static str,
    pub command: String,
}

/// The conversations of the running app: a thin facade over the hub, which
/// holds one per terminal tab and the general one (ADR-0062). The methods
/// without a key are the general conversation, as before. Cheap to clone.
#[derive(Clone)]
pub struct AiState {
    hub: Arc<ConversationHub>,
    /// The tab the window says files dropped on it go to (DESIGN.md 3.6). The OS
    /// drop event reaches Rust without any word from the window, so the window
    /// sets this when its shown tab changes. One window, one value.
    attach_target: Arc<Mutex<Key>>,
}

impl AiState {
    pub fn new(env: Arc<dyn Env>, handle: Handle) -> Self {
        let outbound = Arc::new(AppOutbound::new(env.clone()));
        let providers = Arc::new(AppProviders::new(env.clone()));
        Self::with_parts(env, handle, outbound, providers)
    }

    /// The same, with `approvals` showing the cards of commands that need the
    /// person (T139).
    pub fn with_approvals(
        env: Arc<dyn Env>,
        handle: Handle,
        approvals: Arc<dyn Approvals>,
    ) -> Self {
        let outbound = Arc::new(AppOutbound::new(env.clone()).with_approvals(approvals));
        let providers = Arc::new(AppProviders::new(env.clone()));
        Self::with_parts(env, handle, outbound, providers)
    }

    pub fn with_parts(
        env: Arc<dyn Env>,
        handle: Handle,
        outbound: Arc<AppOutbound>,
        providers: Arc<dyn Providers>,
    ) -> Self {
        Self {
            hub: Arc::new(ConversationHub::new(env, handle, outbound, providers)),
            attach_target: Arc::default(),
        }
    }

    /// Who the device sessions tell about action events and closed connections.
    pub fn observer(&self) -> Arc<dyn ActionObserver> {
        self.hub.clone()
    }

    /// Where device-setting audit events go (ADR-0062 B18).
    pub fn audit_sink(&self) -> Arc<dyn AuditSink + Send + Sync> {
        self.hub.clone()
    }

    /// The files of the keyed tabs, for the history's delete guard.
    pub fn tab_files(&self) -> Vec<Arc<ConversationFiles>> {
        self.hub.tab_files()
    }

    /// The attachment registry for the commands and the drag-drop handler. All tabs share the
    /// general conversation's, so a token from the picker is good in any tab.
    pub fn attachments(&self) -> Arc<serux_store::attach::AttachRegistry> {
        self.hub.general().outbound.registry()
    }

    /// The owner key for files attached to the tab `key`; `None` when the tab is
    /// not open, so a stale or invented key from the window attaches nothing.
    pub fn attach_owner(&self, key: &Key) -> Option<String> {
        self.hub.get(key).map(|t| t.outbound.owner().to_owned())
    }

    /// The model of the tab `key` and whether it takes images, for the check
    /// when an image is added (ADR-0063 I3). `None`: no usable model.
    pub fn vision_of(&self, key: &Key) -> Option<(String, bool)> {
        let tab = self.hub.get(key)?;
        let device = self.device_for(key)?;
        tab.conversation.current_model(device.as_deref())
    }

    /// The tab the window last said it shows.
    pub fn attach_target_key(&self) -> Key {
        self.attach_target
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The window's shown tab, where an OS file drop goes.
    pub fn set_attach_target(&self, key: Key) {
        *self.attach_target.lock().unwrap_or_else(|e| e.into_inner()) = key;
    }

    /// The owner key a drop registers under: the window's shown tab, if open.
    pub fn drop_owner(&self) -> Option<String> {
        let key = self
            .attach_target
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.attach_owner(&key)
    }

    /// A message typed while a turn runs (DESIGN.md 4.9.17 (d)). It waits in memory;
    /// `NotRunning` means the turn already ended, so the window sends it as usual.
    pub fn enqueue_tab(
        &self,
        key: &Key,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
    ) -> Result<u64, OpError> {
        let tab = self.hub.ensure(key).map_err(|_| OpError::Closed)?;
        let device = self.device_for(key).ok_or(OpError::Closed)?;
        tab.conversation
            .enqueue(text, refs, device, confirm_large, confirmed_images)
    }

    /// How many messages wait in the queue of the tab of `key`.
    #[cfg(test)]
    pub(crate) fn queued_len(&self, key: &Key) -> usize {
        self.hub
            .ensure(key)
            .map(|tab| tab.conversation.queued().len())
            .unwrap_or(0)
    }

    /// The person takes a queued message back.
    pub fn unqueue_tab(&self, key: &Key, id: u64) -> Result<(), OpError> {
        let tab = self.hub.ensure(key).map_err(|_| OpError::Closed)?;
        tab.conversation.unqueue(id)
    }

    /// A new turn of the tab starts: the list of this turn's actions starts
    /// empty (T142).
    pub(crate) fn begin_turn_of(&self, tab: &Tab) {
        let conv = tab.files().active_id();
        self.hub.sessions().actions().begin_turn(conv.as_deref());
    }

    pub fn begin_turn(&self) {
        self.begin_turn_of(self.hub.general());
    }

    /// Stop (RL-05, DESIGN.md 4.7.5). Nothing here waits on the model or on the
    /// loop. The ledger closes the actions that never ended first, so what a
    /// dropped executor might still write for them is dropped. With `interrupt`
    /// the person takes the running connections back and Ctrl-C goes to the
    /// command; that has to happen before the turn task is dropped, because
    /// dropping it lets go of the lease and there would be nothing to interrupt.
    /// The audit is written last. Returns the list the panel shows.
    pub fn stop(&self, interrupt: bool) -> Vec<StopItem> {
        self.stop_for(&None, interrupt)
    }

    /// Stop the conversation of `key` only. Empty when it is not open.
    pub fn stop_for(&self, key: &Key, interrupt: bool) -> Vec<StopItem> {
        self.hub.stop(key, interrupt)
    }

    /// End the conversation of a tab (idempotent). The record stays.
    pub fn close(&self, key: &Key) {
        self.hub.close(key);
    }

    /// The hub, for tests that fire what the device sessions would.
    #[cfg(test)]
    pub(crate) fn hub_for_test(&self) -> &ConversationHub {
        &self.hub
    }

    /// Link another tab's connection to chat `chat` of `key` (ADR-0069).
    pub fn link(
        &self,
        key: &str,
        chat: ChatHandle,
        connection: &str,
    ) -> Result<(), crate::conversation_hub::LinkError> {
        self.hub.link(key, chat, connection)
    }

    /// Unlink it again; history stays.
    pub fn unlink(
        &self,
        key: &str,
        chat: ChatHandle,
        connection: &str,
    ) -> Result<(), crate::conversation_hub::LinkError> {
        self.hub.unlink(key, chat, connection)
    }

    /// The connections linked to chat `chat` of `key`.
    pub fn linked_of(&self, key: &str, chat: ChatHandle) -> Vec<String> {
        self.hub.linked_of(key, chat)
    }

    pub fn detach(&self, channel_id: u32) {
        self.hub.detach(channel_id);
    }

    /// The tab's conversation and the channel its events go to. A new key must
    /// be an open connection (ADR-0062).
    pub fn attach_tab(&self, key: &Key, sink: Box<dyn EventSink>) -> Result<Snapshot, KeyError> {
        self.hub.attach(key, sink)
    }

    /// `attach_tab` for one chat of the tab, by handle (DESIGN.md 3.6.2).
    pub fn attach_chat(
        &self,
        key: &Key,
        handle: ChatHandle,
        sink: Box<dyn EventSink>,
    ) -> Result<Snapshot, KeyError> {
        self.hub.attach_chat(key, handle, sink)
    }

    /// Send into the tab of `key`, making it when the key is a new open one.
    /// A refused key is `OpError::Closed`: there is no conversation to send to.
    /// The device comes from the key alone (`device_for`).
    pub fn send_tab(
        &self,
        key: &Key,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
    ) -> Result<(), OpError> {
        self.send_tab_with_images(key, text, refs, confirm_large, Vec::new())
    }

    /// `send_tab` with the image tokens the person confirmed for this one
    /// message. The app refuses an image card whose token is not in the list.
    pub fn send_tab_with_images(
        &self,
        key: &Key,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
    ) -> Result<(), OpError> {
        self.send_tab_with_skill(key, text, refs, confirm_large, confirmed_images, None)
    }

    /// `send_tab_with_images` with the Skill the person chose with `/<name>`.
    /// An unknown name sends nothing (`OpError::NoSuchSkill`).
    pub fn send_tab_with_skill(
        &self,
        key: &Key,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
        skill: Option<String>,
    ) -> Result<(), OpError> {
        let tab = self.hub.ensure(key).map_err(|_| OpError::Closed)?;
        let device = self.device_for(key).ok_or(OpError::Closed)?;
        self.begin_turn_of(&tab);
        tab.conversation
            .send_with_skill(text, refs, device, confirm_large, confirmed_images, skill)
    }

    /// The device a message of `key` is about (ADR-0062 B1, B2): for a tab,
    /// the device of its connection, read now; `None` when that connection is
    /// gone. The general conversation has no device (`Some(None)`), whatever
    /// tab the window has selected, so it touches none (AC-190, RL-26).
    fn device_for(&self, key: &Key) -> Option<Option<String>> {
        match key {
            None => Some(None),
            Some(k) => self.hub.sessions().models().device_of(k).map(Some),
        }
    }

    /// What the next message of `key` would carry, redacted (F-CTX-04). Sends
    /// nothing, writes no audit event, touches no conversation file.
    /// Blocking (credential store, record file).
    pub fn preview(
        &self,
        key: &Key,
        text: &str,
        refs: &[Card],
    ) -> Result<PreviewText, PreviewError> {
        let (outbound, last, told, device) =
            self.preview_parts(key).ok_or(PreviewError::Unavailable)?;
        outbound.preview_with_skills(last.as_deref(), &told, device.as_deref(), text, refs)
    }

    /// What `preview` needs, so a command can run it on a blocking thread:
    /// the outbound, the last context block and the device `send_tab` would
    /// use, so the preview stays the message. `None` for a refused key or a
    /// tab whose connection is gone.
    fn preview_parts(&self, key: &Key) -> Option<PreviewParts> {
        let tab = self.hub.ensure(key).ok()?;
        let device = self.device_for(key)?;
        Some((
            tab.outbound.clone(),
            tab.conversation.last_context(),
            tab.conversation.skills_told(),
            device,
        ))
    }

    pub(crate) fn env(&self) -> &Arc<dyn Env> {
        &self.hub.general().env
    }

    /// The general conversation. It does not depend on connections or
    /// sessions: a closed connection or a new session changes nothing here
    /// (AC-89).
    pub fn conversation(&self) -> Conversation {
        self.hub.general().conversation.clone()
    }

    /// The conversation of an open tab; `None` when there is none (never
    /// opened, or closed).
    pub fn conversation_for(&self, key: &Key) -> Option<Conversation> {
        self.hub.get(key).map(|t| t.conversation.clone())
    }

    /// The id of the conversation the tab has open, if any.
    pub fn active_id_for(&self, key: &Key) -> Option<String> {
        self.hub.get(key)?.files().active_id()
    }

    // -- Multi-chat (T173, DESIGN.md §3.6.2) --------------------------------

    /// Open a new chat in the tab of `key`. Returns its handle.
    pub fn open_chat(&self, key: &Key) -> Result<ChatHandle, KeyError> {
        self.hub.open_chat(key)
    }

    /// The chats open in the tab of `key` and the current one, for a window
    /// that was reloaded and lost its own list.
    pub fn chats_of(&self, key: &Key) -> Option<crate::conversation_hub::OpenChats> {
        self.hub.chats_of(key)
    }

    /// Make `handle` the chat commands without a handle act on (T175).
    pub fn set_current_chat(&self, key: &Key, handle: ChatHandle) {
        self.hub.set_current_chat(key, handle);
    }

    /// Close one chat of a tab; the record stays in the history (T175).
    pub fn close_chat(&self, key: &Key, handle: ChatHandle) {
        self.hub.close_chat(key, handle);
    }

    /// The handle of the default (first) chat in a tab group.
    pub fn default_chat_handle(&self, key: &Key) -> Option<ChatHandle> {
        self.hub.default_chat_handle(key)
    }

    /// Send into a specific chat of the tab of `key`, identified by handle.
    /// Same arguments as `send_tab_with_skill`, but the target is chosen by
    /// the chat handle rather than the tab's current chat (T173).
    #[allow(clippy::too_many_arguments)]
    pub fn send_tab_chat(
        &self,
        key: &Key,
        chat: ChatHandle,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
        skill: Option<String>,
    ) -> Result<(), OpError> {
        let tab = self.hub.get_chat(key, chat).ok_or(OpError::Closed)?;
        let device = self.device_for(key).ok_or(OpError::Closed)?;
        self.begin_turn_of(&tab);
        tab.conversation
            .send_with_skill(text, refs, device, confirm_large, confirmed_images, skill)
    }

    /// The active conversation id of a specific chat by handle.
    pub fn active_id_for_chat(&self, key: &Key, chat: ChatHandle) -> Option<String> {
        self.hub.active_id_for_chat(key, chat)
    }

    /// The phase of a specific chat by handle.
    pub fn phase_of_chat(&self, key: &Key, chat: ChatHandle) -> Option<Phase> {
        self.hub.phase_of_chat(key, chat)
    }

    /// Stop a specific chat by handle.
    pub fn stop_chat(&self, key: &Key, chat: ChatHandle, interrupt: bool) -> Vec<StopItem> {
        self.hub.stop_chat(key, chat, interrupt)
    }

    /// A specific chat in the tab of `key`, by handle. Test-only: the window
    /// does not address individual tabs.
    #[cfg(test)]
    pub(crate) fn hub_get_chat(&self, key: &Key, chat: ChatHandle) -> Option<Arc<Tab>> {
        self.hub.get_chat(key, chat)
    }

    pub fn open_keys(&self) -> Vec<Key> {
        self.hub.open_keys()
    }

    /// An open tab for a command that only makes sense on one: a key with no
    /// conversation (never opened, or closed) is `OpError::Closed`.
    /// What a side question about the conversation of `key` is made of.
    pub(crate) fn aside_parts(&self, key: &Key) -> Result<crate::aside_chat::AsideParts, OpError> {
        let tab = self.tab(key)?;
        Ok(self.hub.aside_parts(&tab))
    }

    pub(crate) fn tab(&self, key: &Key) -> Result<Arc<Tab>, OpError> {
        let tab = self.hub.get(key).ok_or(OpError::Closed)?;
        self.hub.touch(key);
        Ok(tab)
    }

    /// Resolve a (key, optional chat handle) pair to a tab. When `chat` is
    /// `Some`, find that specific chat; otherwise use the tab's current chat.
    pub(crate) fn tab_or_chat(
        &self,
        key: &Key,
        chat: Option<ChatHandle>,
    ) -> Result<Arc<Tab>, OpError> {
        match chat {
            Some(h) => self.hub.get_chat(key, h).ok_or(OpError::Closed),
            None => self.tab(key),
        }
    }

    /// Every open tab, the general one first.
    pub(crate) fn tabs(&self) -> Vec<Arc<Tab>> {
        self.hub.all()
    }

    /// The tabs a mode change of `device` is told to: every open tab of the
    /// device (ADR-0062 B11). The general conversation has no device.
    pub(crate) fn mode_tabs(&self, device: &str) -> Vec<Arc<Tab>> {
        self.hub.mode_tabs(device)
    }

    /// The keys of the open tabs of `device` (T180).
    pub(crate) fn mode_keys(&self, device: &str) -> Vec<String> {
        self.hub.mode_keys(device)
    }

    /// Resume `id` into the tab of `key`; see `ConversationHub::resume`.
    /// Blocking (disk, redactor).
    pub fn resume(
        &self,
        key: &Key,
        id: &str,
        endpoint_id: Option<&str>,
        elsewhere: &[&ConversationFiles],
    ) -> Result<serux_agent::ResumeOutcome, crate::conversation_commands::ResumeRefusal> {
        self.hub.resume(key, id, endpoint_id, elsewhere)
    }

    /// Resume `id` into the tab of `key`, calling `release` just before the
    /// switch; see `ConversationHub::resume_then`. Blocking (disk, redactor).
    pub fn resume_then(
        &self,
        key: &Key,
        id: &str,
        endpoint_id: Option<&str>,
        release: impl FnOnce(),
    ) -> Result<serux_agent::ResumeOutcome, crate::conversation_commands::ResumeRefusal> {
        self.hub.resume_then(key, id, endpoint_id, &[], release)
    }
}

mod commands {
    use super::*;
    use tauri::State;

    // The window may still pass a `device` to the commands that no longer take
    // one: Tauri ignores arguments a command does not declare.

    /// The snapshot of the conversation, and the channel its events go to.
    /// The window calls `ai_detach` with the channel's id when it unmounts.
    #[tauri::command]
    ///
    /// `key` is the connection id of the tab, or none for the general
    /// conversation. A key that is not an open connection is refused.
    pub fn ai_attach(
        key: Option<String>,
        chat: Option<u32>,
        on_event: Channel<AiEvent>,
        ai: State<'_, AiState>,
    ) -> Result<Snapshot, KeyError> {
        let sink = Box::new(ChannelSink(on_event));
        match chat {
            Some(handle) => ai.attach_chat(&key, handle, sink),
            None => ai.attach_tab(&key, sink),
        }
    }

    /// Stop sending events to a channel the window no longer reads (T72).
    #[tauri::command]
    pub fn ai_detach(channel_id: u32, ai: State<'_, AiState>) {
        ai.detach(channel_id);
    }

    /// The device is the tab's connection's; the general conversation has none
    /// (ADR-0062 B1). A `device` the window still sends is ignored.
    /// `chat` selects a specific chat in the tab (T173); absent means current.
    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub fn ai_send(
        key: Option<String>,
        chat: Option<u32>,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Option<Vec<String>>,
        skill: Option<String>,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        let confirmed = confirmed_images.unwrap_or_default();
        match chat {
            Some(h) => ai.send_tab_chat(&key, h, text, refs, confirm_large, confirmed, skill),
            None => ai.send_tab_with_skill(&key, text, refs, confirm_large, confirmed, skill),
        }
    }

    /// A message typed while the turn runs waits in the queue; returns its id.
    #[tauri::command]
    pub fn ai_enqueue(
        key: Option<String>,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        confirmed_images: Option<Vec<String>>,
        ai: State<'_, AiState>,
    ) -> Result<u64, OpError> {
        let confirmed = confirmed_images.unwrap_or_default();
        ai.enqueue_tab(&key, text, refs, confirm_large, confirmed)
    }

    /// The person takes a queued message back; the window puts its text in the input box.
    #[tauri::command]
    pub fn ai_unqueue(key: Option<String>, id: u64, ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.unqueue_tab(&key, id)
    }

    /// What the next `ai_send` with the same arguments would carry, redacted.
    /// Sends nothing and records nothing (F-CTX-04, RL-08).
    #[tauri::command]
    pub async fn ai_preview(
        key: Option<String>,
        text: String,
        refs: Vec<Card>,
        ai: State<'_, AiState>,
    ) -> Result<PreviewText, PreviewError> {
        let parts = ai.preview_parts(&key);
        let (outbound, last, told, device) = parts.ok_or(PreviewError::Unavailable)?;
        tauri::async_runtime::spawn_blocking(move || {
            outbound.preview_with_skills(last.as_deref(), &told, device.as_deref(), &text, &refs)
        })
        .await
        .map_err(|_| PreviewError::Unavailable)?
    }

    /// Stop the turn. With `interrupt` the running command also gets Ctrl-C.
    /// `chat` selects a specific chat in the tab (T173); absent means current.
    /// Returns the list of this turn's actions: what ran, what did not, what is
    /// unknown (T142).
    #[tauri::command]
    pub fn ai_stop(
        key: Option<String>,
        chat: Option<u32>,
        interrupt: Option<bool>,
        ai: State<'_, AiState>,
        aside: State<'_, crate::aside_chat::AsideChat>,
    ) -> Vec<StopItem> {
        aside.stop();
        match chat {
            Some(h) => ai.stop_chat(&key, h, interrupt.unwrap_or(false)),
            None => ai.stop_for(&key, interrupt.unwrap_or(false)),
        }
    }

    /// End the conversation of a tab: stop it, release its files, drop it. The
    /// record stays in the history. Safe to call again.
    #[tauri::command]
    pub fn ai_close(key: Option<String>, ai: State<'_, AiState>) {
        ai.close(&key);
    }

    #[tauri::command]
    pub fn ai_retry(key: Option<String>, ai: State<'_, AiState>) -> Result<(), OpError> {
        let tab = ai.tab(&key)?;
        ai.begin_turn_of(&tab);
        tab.conversation.retry()
    }

    #[tauri::command]
    pub fn ai_continue(key: Option<String>, ai: State<'_, AiState>) -> Result<(), OpError> {
        ai.tab(&key)?.conversation.continue_steps()
    }

    #[tauri::command]
    pub fn ai_switch_endpoint(
        key: Option<String>,
        chat: Option<u32>,
        endpoint_id: String,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        ai.tab_or_chat(&key, chat)?
            .conversation
            .switch_endpoint(&endpoint_id)
    }

    /// The person's answer to the web question on the card of `call_id`.
    #[tauri::command]
    pub fn ai_answer_web(
        key: Option<String>,
        chat: Option<u32>,
        call_id: String,
        answer: serux_agent::web::ask::WebAnswer,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        ai.tab_or_chat(&key, chat)?
            .conversation
            .answer_web(&call_id, answer)
    }

    /// The password typed on the PDF password card of `call_id`, or `None` for
    /// cancel. It is wrapped at once and appears in no event, log or record (RL-03).
    #[tauri::command]
    pub fn ai_answer_pdf_password(
        key: Option<String>,
        chat: Option<u32>,
        call_id: String,
        password: Option<String>,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        let password = password.map(serux_agent::web::ask::PdfPassword::new);
        ai.tab_or_chat(&key, chat)?
            .conversation
            .answer_pdf_password(&call_id, password)
    }

    /// The person's reply to the `request_user_action` card of `call_id`.
    #[tauri::command]
    pub fn ai_answer_user_action(
        key: Option<String>,
        chat: Option<u32>,
        call_id: String,
        done: bool,
        text: String,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        let reply = serux_agent::web::ask::UserReply { done, text };
        ai.tab_or_chat(&key, chat)?
            .conversation
            .answer_user_action(&call_id, reply)
    }

    /// The person's reply to the `ask_user` card of `call_id`: their answers, a skip, or
    /// "ask again" after a model switch (DESIGN.md 4.9.16). `question_audit` as the
    /// error means the event could not be written and the card is still open.
    #[tauri::command]
    pub fn ai_answer_question(
        key: Option<String>,
        chat: Option<u32>,
        call_id: String,
        reply: serux_agent::question::QuestionReply,
        ai: State<'_, AiState>,
    ) -> Result<(), OpError> {
        ai.tab_or_chat(&key, chat)?
            .conversation
            .answer_question(&call_id, reply)
    }

    /// The person's answer to the approval card of `action_id` (T139). The card
    /// stays until this arrives or the turn is stopped. An answer from another
    /// tab than the card's gets the refusal of an unknown id (ADR-0062 B7).
    #[tauri::command]
    pub fn ai_answer_approval(
        key: Option<String>,
        action_id: String,
        answer: crate::ai_approval::AnswerIn,
        desk: State<'_, Arc<crate::ai_approval::ApprovalDesk>>,
    ) -> Result<(), OpError> {
        desk.answer_for(&action_id, &key, answer)
            .map_err(|_| OpError::NoSuchAsk)
    }

    /// The cards still waiting in the tab `key`, so the window can show them
    /// again after a reload or a switch of tabs.
    #[tauri::command]
    pub fn ai_open_approvals(
        key: Option<String>,
        desk: State<'_, Arc<crate::ai_approval::ApprovalDesk>>,
    ) -> Vec<crate::ai_approval::OpenCard> {
        desk.open_cards(&key)
    }

    #[tauri::command]
    pub fn ai_new(key: Option<String>, chat: Option<u32>, ai: State<'_, AiState>) {
        if let Ok(tab) = ai.tab_or_chat(&key, chat) {
            tab.conversation.new_chat();
            tab.clear_links();
        }
    }

    /// The person linked another tab's connection with `@` (ADR-0069). Only the
    /// window calls this; the model has no tool for it.
    #[tauri::command]
    pub fn ai_link(
        key: String,
        chat: u32,
        connection: String,
        ai: State<'_, AiState>,
    ) -> Result<(), crate::conversation_hub::LinkError> {
        ai.link(&key, chat, &connection)
    }

    #[tauri::command]
    pub fn ai_unlink(
        key: String,
        chat: u32,
        connection: String,
        ai: State<'_, AiState>,
    ) -> Result<(), crate::conversation_hub::LinkError> {
        ai.unlink(&key, chat, &connection)
    }

    #[tauri::command]
    pub fn ai_linked(key: String, chat: u32, ai: State<'_, AiState>) -> Vec<String> {
        ai.linked_of(&key, chat)
    }

    /// The window switched to chat `chat` of the tab of `key`: commands without
    /// a handle act on it from now on (DESIGN.md §3.6.2).
    #[tauri::command]
    pub fn ai_set_chat(key: Option<String>, chat: u32, ai: State<'_, AiState>) {
        ai.set_current_chat(&key, chat);
    }

    /// The chats the backend holds for the tab of `key`; `None` when it has none.
    /// A reloaded window calls it so no open chat stays without a tab.
    #[tauri::command]
    pub fn ai_chats(
        key: Option<String>,
        ai: State<'_, AiState>,
    ) -> Option<crate::conversation_hub::OpenChats> {
        ai.chats_of(&key)
    }

    /// The window closed chat `chat` of the tab of `key` (DESIGN.md §3.6.2).
    #[tauri::command]
    pub fn ai_close_chat(key: Option<String>, chat: u32, ai: State<'_, AiState>) {
        ai.close_chat(&key, chat);
    }

    /// Open a new chat in the tab of `key` (T173, DESIGN.md §3.6.2).
    /// Returns the handle of the new chat.
    #[tauri::command]
    pub fn ai_open_chat(
        key: Option<String>,
        ai: State<'_, AiState>,
    ) -> Result<ChatHandle, KeyError> {
        ai.open_chat(&key)
    }
}

pub use commands::*;

#[cfg(test)]
#[path = "ai_commands_tests.rs"]
mod tests;
