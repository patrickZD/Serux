//! T195: Skill draft generation, save and export (DESIGN.md 4.9.7, ADR-0074).
//!
//! Draft generation is one user-triggered, tool-less model request over the
//! finished turns of the tab's conversation. Save writes only the personal
//! `SKILL.md`, and only when the person clicks save; export copies a saved
//! personal Skill to another platform's folder. Every step writes its audit
//! event before the request or the file moves (RL-10). No AI tool can reach
//! these commands (RL-17).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use serux_agent::skill_draft::{self as draft, DraftError};
use serux_agent::skills::{self, SkillSource};
use serux_agent::{OpError, Zeroizing};
use time::OffsetDateTime;

use crate::ai_commands::Env;
use crate::audit_queue::NO_DEVICE;
use crate::chat_log;
use crate::conversation_hub::Tab;
use crate::conversation_resume;

/// Why a Skill action did not complete. `kind` is a stable code the window
/// translates; no path or system text ever goes in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillError {
    pub kind: &'static str,
    /// For a confirmation: `personal`, `builtin` or `target`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<&'static str>,
    /// Failed validation rules, in the order `validate_draft` reports them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<&'static str>,
}

impl SkillError {
    pub(crate) fn of(kind: &'static str) -> Self {
        Self {
            kind,
            existing: None,
            problems: Vec::new(),
        }
    }
}

/// The draft the model returned and its parsed head, when it has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftReply {
    pub text: String,
    pub name: Option<String>,
    pub version: Option<String>,
    /// How many finished turns the material held.
    pub turns: usize,
}

/// The live check of the editor text (ADR-0074 D14, D15): every failed rule
/// and the credential check, so the drawer can list them and disable save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftCheck {
    pub problems: Vec<&'static str>,
    pub name: Option<String>,
    pub version: Option<String>,
    /// What a save would replace: `none`, `personal` or `builtin`.
    pub existing: &'static str,
}

/// A saved personal Skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedReply {
    pub name: String,
    pub version: Option<String>,
    pub replaced: &'static str,
}

/// A copied export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedReply {
    pub name: String,
    pub target: &'static str,
    pub files: usize,
    pub bytes: usize,
    pub replaced: bool,
}

/// Draft generations running now, by conversation id. A stop flags the one of
/// its conversation; a second request for the same conversation is `busy`.
#[derive(Default)]
pub struct DraftGeneration {
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl DraftGeneration {
    fn start(&self, conversation: &str) -> Result<Arc<AtomicBool>, SkillError> {
        let mut map = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if map.contains_key(conversation) {
            return Err(SkillError::of("busy"));
        }
        let flag = Arc::new(AtomicBool::new(false));
        map.insert(conversation.to_owned(), Arc::clone(&flag));
        Ok(flag)
    }

    fn finish(&self, conversation: &str) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(conversation);
    }

    /// Stop the generation of `conversation`, if one runs. No wait (RL-05).
    pub fn stop(&self, conversation: &str) {
        let map = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(flag) = map.get(conversation) {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Folders the person picked in the system dialog, by one-time token
/// (ADR-0074 D24). The window never sends or receives a path.
#[derive(Default)]
pub struct ExportFolders {
    next: AtomicU64,
    picked: Mutex<HashMap<String, PathBuf>>,
}

impl ExportFolders {
    fn put(&self, path: PathBuf) -> String {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let token = format!("f{n}");
        self.picked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token.clone(), path);
        token
    }

    fn take(&self, token: &str) -> Option<PathBuf> {
        self.picked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(token)
    }

    /// Puts a token back after a `needs_confirm` refusal, so the confirmed
    /// retry reuses the same picked folder (ADR-0074 D24).
    fn restore(&self, token: String, path: PathBuf) {
        self.picked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(token, path);
    }
}

/// Whether the conversation has at least one finished turn to draft from.
pub(crate) fn ready_in(tab: &Tab) -> Result<bool, SkillError> {
    let Some(id) = tab.files().active_id() else {
        return Ok(false);
    };
    let loaded =
        conversation_resume::load(tab.files(), &id).map_err(|_| SkillError::of("failed"))?;
    Ok(draft::material(&loaded.lines, &loaded.skipped).turns > 0)
}

/// The credential values of `device` as the redactor sees them.
fn secrets_of(env: &dyn Env, device: Option<&str>) -> Result<Vec<Zeroizing<String>>, SkillError> {
    let loaded = serux_store::endpoints::load(env.home()).map_err(|_| SkillError::of("failed"))?;
    if loaded.problem.is_some() {
        return Err(SkillError::of("endpoint_unusable"));
    }
    crate::ai_commands::load_secrets(env, device, &loaded.endpoints, false)
        .map_err(|_| SkillError::of("redaction"))
}

/// What a save of `name` would replace (ADR-0074 D17): `personal` when
/// `<home>/skills/<name>/SKILL.md` is there, else `builtin` when the bundled
/// directory has a Skill of that name, else `none`.
fn existing_of(env: &dyn Env, name: &str) -> &'static str {
    let personal = env
        .home()
        .join("skills")
        .join(name)
        .join(skills::SKILL_ENTRY);
    if std::fs::symlink_metadata(&personal).is_ok() {
        return "personal";
    }
    let builtin = env.skills().is_some_and(|s| {
        s.catalog()
            .entries()
            .iter()
            .any(|e| e.source == SkillSource::Builtin && e.name == name)
    });
    if builtin {
        "builtin"
    } else {
        "none"
    }
}

/// Validation and the credential check of one draft text (ADR-0074 D14, D15).
fn check_secrets(env: &dyn Env, text: &str, secrets: &[Zeroizing<String>]) -> DraftCheck {
    let refs: Vec<&str> = secrets.iter().map(|s| s.as_str()).collect();
    let mut problems: Vec<&'static str> = Vec::new();
    let head = match skills::validate_draft(text) {
        Ok(head) => Some(head),
        Err(list) => {
            problems.extend(list.iter().map(|p| p.code()));
            None
        }
    };
    if serux_store::chat::holds_secret(&serde_json::Value::String(text.to_owned()), &refs) {
        problems.push("credential");
    }
    let name = head.as_ref().map(|h| h.name.clone());
    let version = head.as_ref().and_then(|h| h.version.clone());
    let existing = match &name {
        Some(n) => existing_of(env, n),
        None => "none",
    };
    DraftCheck {
        problems,
        name,
        version,
        existing,
    }
}

pub(crate) fn check_with(
    env: &dyn Env,
    device: Option<&str>,
    text: &str,
) -> Result<DraftCheck, SkillError> {
    let secrets = secrets_of(env, device)?;
    Ok(check_secrets(env, text, &secrets))
}

/// The category written to `llm.error` for a draft failure (ADR-0074).
fn error_category(error: &DraftError) -> &'static str {
    match error {
        DraftError::Cancelled => "cancelled",
        DraftError::Empty => "empty",
        DraftError::Llm(e) => chat_log::category_of(e),
    }
}

fn draft_error(error: &DraftError) -> SkillError {
    SkillError::of(error_category(error))
}

fn redaction_hits(body: &serde_json::Value) -> usize {
    let text = body.to_string();
    text.matches("<REDACTED:").count() + text.matches("<CUSTOM_").count()
}

/// Generates one draft for `tab`'s conversation `id`. `llm.request` is written
/// before the request, `skill_draft.generated` before the draft is returned
/// (RL-10). Nothing is written to `chat.jsonl` or `meta.json`.
pub(crate) async fn generate_in(
    tab: &Tab,
    id: &str,
    cancel: &AtomicBool,
) -> Result<DraftReply, SkillError> {
    let loaded =
        conversation_resume::load(tab.files(), id).map_err(|_| SkillError::of("failed"))?;
    let material = draft::material(&loaded.lines, &loaded.skipped);
    if material.turns == 0 {
        return Err(SkillError::of("no_material"));
    }
    let res = tab
        .conversation
        .resolve_endpoint(tab.device())
        .map_err(|e| match e {
            OpError::NoEndpoint => SkillError::of("no_endpoint"),
            _ => SkillError::of("endpoint_unusable"),
        })?;
    let (redactor, secrets) = tab
        .outbound
        .draft_redactor(tab.device())
        .map_err(|r| match r {
            serux_agent::ports::Refusal::Redaction => SkillError::of("redaction"),
            serux_agent::ports::Refusal::Audit => SkillError::of("audit"),
            serux_agent::ports::Refusal::Credential => SkillError::of("credential"),
            serux_agent::ports::Refusal::Unavailable => SkillError::of("endpoint_unusable"),
        })?;
    let device = tab.device().unwrap_or(NO_DEVICE);
    let ctx = chat_log::TurnCtx {
        device,
        endpoint_id: &res.endpoint.id,
        model: &res.endpoint.model,
        turn: 0,
        prompt_version: "",
        purpose: "skill_draft",
    };
    let now = OffsetDateTime::now_utc();
    let (req, body) = match draft::build_request(&res, &redactor, &material) {
        Ok(pair) => pair,
        Err(_) => {
            chat_log::skill_draft_error(tab.files(), &ctx, now, "redaction");
            return Err(SkillError::of("redaction"));
        }
    };
    let secret_refs: Vec<&str> = secrets.iter().map(|s| s.as_str()).collect();
    let hits = redaction_hits(&body);
    let bytes = draft::request_bytes(&req, &body);
    chat_log::skill_draft_request(tab.files(), &ctx, now, &body, bytes, hits, &secret_refs)
        .map_err(|r| match r {
            chat_log::Refusal::Audit => SkillError::of("audit"),
            chat_log::Refusal::Credential => SkillError::of("credential"),
            chat_log::Refusal::Redaction => SkillError::of("redaction"),
        })?;
    let text = match draft::run(&res, req, cancel).await {
        Ok(text) => text,
        Err(e) => {
            if !matches!(e, DraftError::Cancelled) {
                chat_log::skill_draft_error(tab.files(), &ctx, now, error_category(&e));
            }
            return Err(draft_error(&e));
        }
    };
    if serux_store::chat::holds_secret(&serde_json::Value::String(text.clone()), &secret_refs) {
        chat_log::skill_draft_error(tab.files(), &ctx, now, "redaction");
        return Err(SkillError::of("credential"));
    }
    let head = skills::validate_draft(&text).ok();
    let name = head.as_ref().map(|h| h.name.clone());
    let version = head.as_ref().and_then(|h| h.version.clone());
    chat_log::skill_draft_generated(
        tab.files(),
        device,
        now,
        id,
        name.as_deref(),
        material.turns,
    )
    .map_err(|_| SkillError::of("audit"))?;
    Ok(DraftReply {
        text,
        name,
        version,
        turns: material.turns,
    })
}

/// Whether `path` exists and is a symbolic link or a reparse point (a Windows
/// directory junction counts). A missing path is not a link.
fn is_link(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Creates `dir` and any missing parents. An existing component that is a link
/// or is not a directory is refused (ADR-0074 D16, D20).
fn ensure_dir_chain(dir: &Path) -> Result<(), SkillError> {
    if dir.as_os_str().is_empty() {
        return Ok(());
    }
    if let Ok(meta) = std::fs::symlink_metadata(dir) {
        if is_link(dir) {
            return Err(SkillError::of("link_refused"));
        }
        if meta.is_dir() {
            return Ok(());
        }
        return Err(SkillError::of("write_failed"));
    }
    if let Some(parent) = dir.parent() {
        ensure_dir_chain(parent)?;
    }
    match std::fs::create_dir(dir) {
        Ok(()) => Ok(()),
        Err(_) => {
            let ok = !is_link(dir) && std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir());
            if ok {
                Ok(())
            } else {
                Err(SkillError::of("write_failed"))
            }
        }
    }
}

/// A file the write is about to replace must not be a link or a directory.
fn ensure_target_file(path: &Path) -> Result<(), SkillError> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if is_link(path) {
                return Err(SkillError::of("link_refused"));
            }
            if meta.is_dir() {
                return Err(SkillError::of("write_failed"));
            }
            Ok(())
        }
        Err(_) => Ok(()),
    }
}

/// Writes `<home>/skills/<name>/SKILL.md` through a temp file in the same
/// directory and a rename (ADR-0074 D16). Links on the way are refused.
fn write_skill(home: &Path, name: &str, text: &str) -> Result<(), SkillError> {
    if !skills::is_valid_name(name) {
        return Err(SkillError::of("invalid"));
    }
    let skills_dir = home.join("skills");
    ensure_dir_chain(&skills_dir)?;
    let dir = skills_dir.join(name);
    ensure_dir_chain(&dir)?;
    let path = dir.join(skills::SKILL_ENTRY);
    ensure_target_file(&path)?;
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
    let tmp = dir.join(format!(
        ".{}.tmp-{}-{nanos}",
        skills::SKILL_ENTRY,
        std::process::id()
    ));
    if std::fs::write(&tmp, text.as_bytes()).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(SkillError::of("write_failed"));
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(SkillError::of("write_failed"));
    }
    Ok(())
}

/// Validates, checks the credentials, asks for confirmation and writes one
/// personal Skill. `skill.saved` is written before the file (RL-10).
pub(crate) fn save_with(
    env: &dyn Env,
    device: Option<&str>,
    conversation: &str,
    text: &str,
    replace: bool,
    now: OffsetDateTime,
) -> Result<SavedReply, SkillError> {
    let secrets = secrets_of(env, device)?;
    let check = check_secrets(env, text, &secrets);
    if !check.problems.is_empty() {
        return Err(SkillError {
            kind: "invalid",
            existing: None,
            problems: check.problems,
        });
    }
    let Some(name) = check.name else {
        return Err(SkillError::of("invalid"));
    };
    if check.existing != "none" && !replace {
        return Err(SkillError {
            kind: "needs_confirm",
            existing: Some(check.existing),
            problems: Vec::new(),
        });
    }
    let version = check.version.clone();
    let sha = serux_store::attach_image::sha256_hex(text.as_bytes());
    chat_log::skill_saved(
        env.conversation(),
        device.unwrap_or(NO_DEVICE),
        now,
        chat_log::SkillSaved {
            conversation,
            name: &name,
            version: version.as_deref(),
            bytes: text.len(),
            sha256: &sha,
            replaced: check.existing,
        },
    )
    .map_err(|_| SkillError::of("audit"))?;
    write_skill(env.home(), &name, text)?;
    Ok(SavedReply {
        name,
        version,
        replaced: check.existing,
    })
}

/// Reads the regular files of a Skill directory, relative path and bytes.
/// Symbolic links and reparse points are left out (ADR-0074 D20).
fn collect_files(
    dir: &Path,
    rel: &Path,
    out: &mut Vec<(PathBuf, Vec<u8>)>,
) -> Result<(), SkillError> {
    let entries = std::fs::read_dir(dir).map_err(|_| SkillError::of("write_failed"))?;
    let mut sorted: Vec<_> = entries.filter_map(Result::ok).collect();
    sorted.sort_by_key(|e| e.file_name());
    for entry in sorted {
        let path = entry.path();
        if is_link(&path) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let next = rel.join(entry.file_name());
        if meta.is_dir() {
            collect_files(&path, &next, out)?;
        } else if meta.is_file() {
            let bytes = std::fs::read(&path).map_err(|_| SkillError::of("write_failed"))?;
            out.push((next, bytes));
        }
    }
    Ok(())
}

/// The root folder of a target (ADR-0074 D22). Only fixed paths under the user
/// home or the folder the system dialog returned for this one export; no path
/// comes from the window.
fn export_root(
    target: &str,
    folder_token: Option<&str>,
    folders: &ExportFolders,
) -> Result<(&'static str, PathBuf), SkillError> {
    let home = || {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .ok_or_else(|| SkillError::of("write_failed"))
    };
    match target {
        "claude-code" => Ok(("claude-code", home()?.join(".claude").join("skills"))),
        "codex" => Ok(("codex", home()?.join(".agents").join("skills"))),
        "cursor" => Ok((
            "cursor",
            home()?.join(".cursor").join("agents").join("skills"),
        )),
        "folder" => {
            let token = folder_token.ok_or_else(|| SkillError::of("invalid"))?;
            let path = folders
                .take(token)
                .ok_or_else(|| SkillError::of("invalid"))?;
            Ok(("folder", path))
        }
        _ => Err(SkillError::of("invalid")),
    }
}

/// Copies one saved personal Skill into `dest_root/<name>/`, byte for byte.
/// `skill.exported` is written before the copy (RL-10). The target must be
/// confirmed when `<name>/SKILL.md` is already there.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_with(
    env: &dyn Env,
    device: Option<&str>,
    conversation: &str,
    name: &str,
    target: &'static str,
    dest_root: &Path,
    replace: bool,
    now: OffsetDateTime,
) -> Result<ExportedReply, SkillError> {
    if !skills::is_valid_name(name) {
        return Err(SkillError::of("not_found"));
    }
    let catalog = env.skills().map(|s| s.catalog()).unwrap_or_default();
    let entry = catalog
        .entries()
        .iter()
        .find(|e| e.name == name && e.source == SkillSource::Personal && e.is_loadable())
        .cloned();
    let Some(entry) = entry else {
        return Err(SkillError::of("not_found"));
    };
    let src = env.home().join("skills").join(name);
    if is_link(&src) || !src.is_dir() {
        return Err(SkillError::of("link_refused"));
    }
    let dest = dest_root.join(name);
    let dest_entry = dest.join(skills::SKILL_ENTRY);
    let replaced = std::fs::symlink_metadata(&dest_entry).is_ok();
    if replaced {
        if is_link(&dest_entry) || is_link(&dest) {
            return Err(SkillError::of("link_refused"));
        }
        if !replace {
            return Err(SkillError {
                kind: "needs_confirm",
                existing: Some("target"),
                problems: Vec::new(),
            });
        }
    }
    let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    collect_files(&src, Path::new(""), &mut files)?;
    let bytes: usize = files.iter().map(|(_, b)| b.len()).sum();
    chat_log::skill_exported(
        env.conversation(),
        device.unwrap_or(NO_DEVICE),
        now,
        chat_log::SkillExported {
            conversation,
            name,
            version: entry.version.as_deref(),
            target,
            files: files.len(),
            bytes,
            replaced,
        },
    )
    .map_err(|_| SkillError::of("audit"))?;
    ensure_dir_chain(dest_root)?;
    ensure_dir_chain(&dest)?;
    for (rel, content) in &files {
        let path = dest.join(rel);
        if let Some(parent) = path.parent() {
            ensure_dir_chain(parent)?;
        }
        ensure_target_file(&path)?;
        std::fs::write(&path, content).map_err(|_| SkillError::of("write_failed"))?;
    }
    Ok(ExportedReply {
        name: name.to_owned(),
        target,
        files: files.len(),
        bytes,
        replaced,
    })
}

mod commands {
    use tauri::async_runtime::spawn_blocking;
    use tauri::State;
    use time::OffsetDateTime;

    use super::{
        check_with, export_root, export_with, generate_in, ready_in, save_with, DraftCheck,
        DraftGeneration, DraftReply, ExportFolders, ExportedReply, SavedReply, SkillError,
    };
    use crate::ai_commands::{AiState, Env};
    use crate::checkpoint_commands::tab_of;

    fn not_open() -> SkillError {
        SkillError::of("not_open")
    }

    /// Whether the tab's conversation has a finished answer to draft from.
    #[tauri::command]
    pub async fn skill_draft_ready(
        key: Option<String>,
        chat: Option<u32>,
        ai: State<'_, AiState>,
    ) -> Result<bool, SkillError> {
        let tab = tab_of(&ai, &key, chat).map_err(|_| not_open())?;
        spawn_blocking(move || ready_in(&tab))
            .await
            .unwrap_or_else(|_| Err(SkillError::of("failed")))
    }

    /// Generate one draft from the finished turns of the tab's conversation.
    #[tauri::command]
    pub async fn skill_draft_generate(
        key: Option<String>,
        chat: Option<u32>,
        ai: State<'_, AiState>,
        drafts: State<'_, DraftGeneration>,
    ) -> Result<DraftReply, SkillError> {
        let tab = tab_of(&ai, &key, chat).map_err(|_| not_open())?;
        let id = tab
            .files()
            .active_id()
            .ok_or_else(|| SkillError::of("no_material"))?;
        let cancel = drafts.start(&id)?;
        let result = generate_in(&tab, &id, &cancel).await;
        drafts.finish(&id);
        result
    }

    /// Stop the draft generation of `conversation_id`, keeping the previous
    /// draft. No wait (RL-05).
    #[tauri::command]
    pub fn skill_draft_stop(conversation_id: String, drafts: State<'_, DraftGeneration>) {
        drafts.stop(&conversation_id);
    }

    /// Validate the editor text against the loader rules and the credential list.
    #[tauri::command]
    pub async fn skill_draft_check(
        key: Option<String>,
        chat: Option<u32>,
        text: String,
        ai: State<'_, AiState>,
    ) -> Result<DraftCheck, SkillError> {
        let tab = tab_of(&ai, &key, chat).map_err(|_| not_open())?;
        spawn_blocking(move || {
            let env: &dyn Env = &*tab.env;
            check_with(env, tab.device(), &text)
        })
        .await
        .unwrap_or_else(|_| Err(SkillError::of("failed")))
    }

    /// Save the editor text to `<home>/skills/<name>/SKILL.md`.
    #[tauri::command]
    pub async fn skill_draft_save(
        key: Option<String>,
        chat: Option<u32>,
        text: String,
        replace: bool,
        ai: State<'_, AiState>,
    ) -> Result<SavedReply, SkillError> {
        let tab = tab_of(&ai, &key, chat).map_err(|_| not_open())?;
        spawn_blocking(move || {
            let id = tab.files().active_id().ok_or_else(not_open)?;
            let env: &dyn Env = &*tab.env;
            save_with(
                env,
                tab.device(),
                &id,
                &text,
                replace,
                OffsetDateTime::now_utc(),
            )
        })
        .await
        .unwrap_or_else(|_| Err(SkillError::of("failed")))
    }

    /// Pick a folder for one export. Returns a one-time token; the window never
    /// sees or sends a path.
    #[tauri::command]
    pub async fn skill_export_pick_folder(
        app: tauri::AppHandle,
        folders: State<'_, ExportFolders>,
    ) -> Result<Option<String>, SkillError> {
        use tauri_plugin_dialog::DialogExt;
        let picked = app
            .dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok());
        Ok(picked.map(|p| folders.put(p)))
    }

    /// Copy a saved personal Skill to `target`: `claude-code`, `codex`,
    /// `cursor` or `folder` (with the token of the picked folder).
    #[allow(clippy::too_many_arguments)]
    #[tauri::command]
    pub async fn skill_export(
        key: Option<String>,
        chat: Option<u32>,
        name: String,
        target: String,
        folder_token: Option<String>,
        replace: bool,
        ai: State<'_, AiState>,
        folders: State<'_, ExportFolders>,
    ) -> Result<ExportedReply, SkillError> {
        let tab = tab_of(&ai, &key, chat).map_err(|_| not_open())?;
        let token = folder_token.clone();
        let (target_id, root) = export_root(&target, folder_token.as_deref(), &folders)?;
        let restore = root.clone();
        let result = spawn_blocking(move || {
            let id = tab.files().active_id().ok_or_else(not_open)?;
            let env: &dyn Env = &*tab.env;
            export_with(
                env,
                tab.device(),
                &id,
                &name,
                target_id,
                &root,
                replace,
                OffsetDateTime::now_utc(),
            )
        })
        .await
        .unwrap_or_else(|_| Err(SkillError::of("failed")));
        if matches!(
            &result,
            Err(SkillError {
                kind: "needs_confirm",
                ..
            })
        ) {
            if let Some(token) = token {
                folders.restore(token, restore);
            }
        }
        result
    }
}

pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir()
                .join(format!("serux-skill-draft-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("create temp dir");
            Self(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const DRAFT: &str = "---\nname: uart-boot\ndescription: UART boot triage.\nmetadata:\n  version: \"1.0.0\"\n---\n# UART boot triage\n\nRun `help`.\n";

    #[test]
    fn write_skill_creates_the_directory_and_writes_the_bytes() {
        let d = Dir::new("write");

        write_skill(&d.0, "uart-boot", DRAFT).expect("write");

        let path = d.0.join("skills").join("uart-boot").join("SKILL.md");
        assert_eq!(std::fs::read(&path).unwrap(), DRAFT.as_bytes());
        let left: Vec<_> = std::fs::read_dir(d.0.join("skills").join("uart-boot"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["SKILL.md"], "no temp file is left behind");
    }

    #[test]
    fn write_skill_refuses_a_name_that_is_not_a_skill_name() {
        let d = Dir::new("badname");
        for name in ["../evil", "Uart", "a/b", "-x", "a--b"] {
            let got = write_skill(&d.0, name, DRAFT);
            assert_eq!(got, Err(SkillError::of("invalid")), "{name}");
        }
        assert!(!d.0.join("skills").exists());
    }

    #[test]
    fn write_skill_refuses_a_skills_directory_or_skill_that_is_a_link() {
        let d = Dir::new("link");
        let outside = d.0.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        // The skills directory itself is a link.
        std::fs::create_dir_all(d.0.join("skills")).unwrap();
        // On Windows a directory symlink needs a privilege; a junction does not.
        let linked = link_dir(&outside, &d.0.join("skills").join("uart-boot"));
        if !linked {
            return;
        }

        let got = write_skill(&d.0, "uart-boot", DRAFT);

        assert_eq!(got, Err(SkillError::of("link_refused")));
        assert!(!d.0.join("outside").join("SKILL.md").exists());
    }

    fn link_dir(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output();
            matches!(status, Ok(o) if o.status.success())
        }
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }

    #[test]
    fn collect_files_skips_links_and_keeps_the_tree() {
        let d = Dir::new("collect");
        let skill = d.0.join("skill");
        std::fs::create_dir_all(skill.join("references")).unwrap();
        std::fs::write(skill.join("SKILL.md"), b"main").unwrap();
        std::fs::write(skill.join("references").join("a.md"), b"ref").unwrap();
        let outside = d.0.join("secret.txt");
        std::fs::write(&outside, b"secret").unwrap();
        let _ = link_file(&outside, &skill.join("evil.md"));
        let mut files = Vec::new();

        collect_files(&skill, Path::new(""), &mut files).unwrap();

        let mut names: Vec<_> = files
            .iter()
            .map(|(p, _)| p.to_string_lossy().replace('\\', "/"))
            .collect();
        names.sort();
        assert_eq!(names, ["SKILL.md", "references/a.md"]);
    }

    fn link_file(target: &Path, link: &Path) -> bool {
        #[cfg(windows)]
        {
            let status = std::process::Command::new("cmd")
                .args(["/C", "mklink"])
                .arg(link)
                .arg(target)
                .output();
            matches!(status, Ok(o) if o.status.success())
        }
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }

    #[test]
    fn draft_generation_is_one_at_a_time_and_stop_flags_the_running_conversation() {
        let g = DraftGeneration::default();
        let flag = g.start("c1").unwrap();
        assert!(matches!(
            g.start("c1"),
            Err(SkillError { kind: "busy", .. })
        ));
        let other = g.start("c2").unwrap();

        g.stop("c1");

        assert!(flag.load(Ordering::SeqCst));
        assert!(!other.load(Ordering::SeqCst));
        g.finish("c1");
        assert!(g.start("c1").is_ok());
    }

    #[test]
    fn export_root_uses_the_fixed_platform_folders_and_a_one_time_folder_token() {
        let folders = ExportFolders::default();
        let token = folders.put(PathBuf::from("/picked/dir"));

        let got = export_root("folder", Some(&token), &folders).unwrap();

        assert_eq!(got.0, "folder");
        assert_eq!(got.1, PathBuf::from("/picked/dir"));
        assert!(
            export_root("folder", Some(&token), &folders).is_err(),
            "a token works once"
        );
        folders.restore(token.clone(), PathBuf::from("/picked/dir"));
        assert_eq!(
            export_root("folder", Some(&token), &folders).unwrap().1,
            PathBuf::from("/picked/dir"),
            "a restored token works once more"
        );
        assert!(export_root("desktop", None, &folders).is_err());
        let codex = export_root("codex", None, &folders).unwrap();
        assert_eq!(codex.0, "codex");
        assert!(codex.1.ends_with(PathBuf::from(".agents").join("skills")));
    }
}
