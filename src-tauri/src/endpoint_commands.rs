//! Endpoint settings commands (T52, DESIGN.md 4.10.3). Wiring only: the file
//! rules live in `serux_store::endpoints`, the key store in `CredentialVault`.
//!
//! The key crosses into the backend once, in `endpoint_save`, and is written to
//! the credential store and wiped. Nothing here returns it, and the window gets
//! only "a key is saved" (RL-03, RL-15).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_store::endpoints::{
    self, suggest_id, Effort, Endpoint, Endpoints, Location, Protocol, ToolSupport,
};
use serux_store::meta::CredentialRef;
use serux_store::StoreError;
use serux_types::ids::EndpointId;
use serux_types::secret::WriteBytes;

/// Error sent to the window. A code the window translates, and a message that
/// names a setting but no path and no value.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EndpointError {
    pub code: &'static str,
    pub message: String,
}

fn err(code: &'static str, message: impl Into<String>) -> EndpointError {
    EndpointError {
        code,
        message: message.into(),
    }
}

impl From<StoreError> for EndpointError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::InvalidInput(why) => err("invalid", why),
            StoreError::NotFound(_) => err("notFound", "no such endpoint"),
            StoreError::Credential(_) => err(
                "credentialStore",
                "the system credential store could not be used",
            ),
            // The text of an I/O error carries file paths, so none of it is sent.
            _ => err("storage", "could not read or write the endpoint settings"),
        }
    }
}

fn credential_error(e: CredentialError) -> EndpointError {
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

/// What the window sends to add or change an endpoint. `id` is empty for a new one.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointInput {
    pub id: Option<String>,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    pub location: String,
    pub effort: Option<String>,
    pub proxy: Option<String>,
    pub context_tokens: Option<u32>,
    /// The most tokens one answer may have. Absent from an older window: the default.
    #[serde(default)]
    pub max_output_tokens: Option<u32>,
    /// The model takes images (ADR-0063). Absent from an older window: false.
    #[serde(default)]
    pub vision: bool,
    pub key: KeyChange,
}

/// What to do with the key. `Set` is the only way a key enters the backend.
#[derive(Clone, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum KeyChange {
    Keep,
    Set(String),
    Remove,
}

// A derived `Debug` would print the key.
impl std::fmt::Debug for KeyChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyChange::Keep => f.write_str("Keep"),
            KeyChange::Set(_) => f.write_str("Set(..)"),
            KeyChange::Remove => f.write_str("Remove"),
        }
    }
}

/// One endpoint as the window sees it. `has_key` says a key is saved; there is
/// no field that could hold the key or the reference to it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EndpointView {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub base_url: String,
    pub model: String,
    pub location: String,
    pub has_key: bool,
    pub effort: Option<String>,
    pub proxy: Option<String>,
    pub context_tokens: Option<u32>,
    pub max_output_tokens: Option<u32>,
    /// `unknown`, `yes` or `no`. `unknown` counts as `no` until probed.
    pub tools: String,
    pub vision: bool,
    pub is_default: bool,
}

impl EndpointView {
    fn of(e: &Endpoint, default: Option<&EndpointId>) -> Self {
        Self {
            id: e.id.to_string(),
            name: e.name.clone(),
            protocol: e.protocol.as_str().to_owned(),
            base_url: e.base_url.clone(),
            model: e.model.clone(),
            location: e.location.as_str().to_owned(),
            has_key: e.key_ref.is_some(),
            effort: e.effort.map(|v| v.as_str().to_owned()),
            proxy: e.proxy.clone(),
            context_tokens: e.context_tokens,
            max_output_tokens: e.max_output_tokens,
            tools: e.tools.as_str().to_owned(),
            vision: e.vision,
            is_default: default == Some(&e.id),
        }
    }

    #[cfg(test)]
    pub fn sample() -> Self {
        Self {
            id: "main".into(),
            name: "Main".into(),
            protocol: "anthropic".into(),
            base_url: "https://api.anthropic.com".into(),
            model: "m".into(),
            location: "cloud".into(),
            has_key: true,
            effort: None,
            proxy: None,
            context_tokens: None,
            max_output_tokens: None,
            tools: "yes".into(),
            vision: false,
            is_default: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EndpointList {
    pub endpoints: Vec<EndpointView>,
    pub default: Option<String>,
    /// Why `endpoints.toml` was not used, when it was not. The file is left as it is.
    pub problem: Option<String>,
}

/// The list as it stands, or the reason the file cannot be used. Commands that
/// change the file go through this, so a hand-broken file is never replaced.
fn load_usable(home: &Path) -> Result<Endpoints, EndpointError> {
    let loaded = endpoints::load(home)?;
    match loaded.problem {
        Some(why) => Err(err("fileProblem", why)),
        None => Ok(loaded.endpoints),
    }
}

pub fn list_in(home: &Path) -> Result<EndpointList, EndpointError> {
    let loaded = endpoints::load(home)?;
    let all = loaded.endpoints;
    Ok(EndpointList {
        endpoints: all
            .endpoints
            .iter()
            .map(|e| EndpointView::of(e, all.default.as_ref()))
            .collect(),
        default: all.default.as_ref().map(ToString::to_string),
        problem: loaded.problem,
    })
}

fn parse<T>(key: &str, text: &str, f: fn(&str) -> Option<T>) -> Result<T, EndpointError> {
    f(text).ok_or_else(|| {
        err(
            "invalid",
            format!("{key} has a value this version does not know"),
        )
    })
}

/// A setting that may be absent or empty.
fn optional<T>(
    key: &str,
    text: &Option<String>,
    f: fn(&str) -> Option<T>,
) -> Result<Option<T>, EndpointError> {
    match text.as_deref().filter(|t| !t.is_empty()) {
        Some(t) => parse(key, t, f).map(Some),
        None => Ok(None),
    }
}

/// Builds the endpoint the input describes. `previous` is the stored one when
/// editing. The probe result is kept only while the protocol, address and model
/// are the same, since it described that endpoint.
fn build(
    input: &EndpointInput,
    id: EndpointId,
    previous: Option<&Endpoint>,
) -> Result<Endpoint, EndpointError> {
    let protocol = parse("protocol", &input.protocol, Protocol::parse)?;
    let tools = match (protocol, previous) {
        (Protocol::Anthropic, _) => ToolSupport::Yes,
        (Protocol::Openai, Some(p))
            if p.protocol == protocol && p.base_url == input.base_url && p.model == input.model =>
        {
            p.tools
        }
        (Protocol::Openai, _) => ToolSupport::Unknown,
    };
    let endpoint = Endpoint {
        key_ref: previous.and_then(|p| p.key_ref.clone()),
        effort: optional("effort", &input.effort, Effort::parse)?,
        id,
        name: input.name.trim().to_owned(),
        protocol,
        base_url: input.base_url.trim().to_owned(),
        model: input.model.trim().to_owned(),
        location: parse("location", &input.location, Location::parse)?,
        proxy: input.proxy.clone().filter(|p| !p.trim().is_empty()),
        context_tokens: input.context_tokens,
        max_output_tokens: input.max_output_tokens,
        tools,
        vision: input.vision,
    };
    Ok(endpoint)
}

/// `vault` is `None` when the credential store could not be opened: then only a
/// save that leaves the key alone can succeed.
pub fn save_in(
    home: &Path,
    vault: Option<&CredentialVault>,
    input: EndpointInput,
) -> Result<EndpointView, EndpointError> {
    let mut all = load_usable(home)?;
    let (id, previous) = match &input.id {
        Some(text) => {
            let id = EndpointId::new(text).map_err(|e| err("invalid", format!("id: {e}")))?;
            let previous = all.endpoints.iter().find(|e| e.id == id).cloned();
            if previous.is_none() {
                return Err(err("notFound", "no such endpoint"));
            }
            (id, previous)
        }
        None => (suggest_id(&input.name, &all.endpoints), None),
    };
    let mut endpoint = build(&input, id.clone(), previous.as_ref())?;
    let reference = CredentialRef::endpoint(&id);
    match &input.key {
        KeyChange::Keep => {}
        KeyChange::Set(_) | KeyChange::Remove => {
            endpoint.key_ref = matches!(input.key, KeyChange::Set(_)).then(|| reference.clone());
        }
    }
    // Check everything before the key store is touched: a refused save must not
    // leave a key behind.
    endpoint.validate().map_err(|why| err("invalid", why))?;
    apply_key(vault, &reference, &input.key)?;
    match previous {
        Some(_) => {
            if let Some(slot) = all.endpoints.iter_mut().find(|e| e.id == id) {
                *slot = endpoint;
            }
        }
        None => all.endpoints.push(endpoint),
    }
    if all.default.is_none() {
        all.default = Some(id.clone());
    }
    if let Err(e) = endpoints::save(home, &all) {
        if let (KeyChange::Set(_), None, Some(vault)) = (&input.key, &input.id, vault) {
            // A new endpoint that could not be written must not leave its key.
            let _ = vault.delete(&reference);
        }
        return Err(e.into());
    }
    let saved = all
        .endpoints
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| err("storage", "the saved endpoint is missing"))?;
    Ok(EndpointView::of(saved, all.default.as_ref()))
}

fn apply_key(
    vault: Option<&CredentialVault>,
    reference: &CredentialRef,
    change: &KeyChange,
) -> Result<(), EndpointError> {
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

pub fn delete_in(home: &Path, vault: &CredentialVault, id: &str) -> Result<(), EndpointError> {
    load_usable(home)?;
    let id = EndpointId::new(id).map_err(|_| err("notFound", "no such endpoint"))?;
    endpoints::delete_endpoint(home, vault, &id)?;
    Ok(())
}

pub fn set_default_in(home: &Path, id: &str) -> Result<(), EndpointError> {
    let mut all = load_usable(home)?;
    let id = EndpointId::new(id).map_err(|_| err("notFound", "no such endpoint"))?;
    if !all.endpoints.iter().any(|e| e.id == id) {
        return Err(err("notFound", "no such endpoint"));
    }
    all.default = Some(id);
    endpoints::save(home, &all)?;
    Ok(())
}

/// Records what "test connection" learned about tool calling (F-LLM-03).
pub fn set_tools_in(home: &Path, id: &str, tools: &str) -> Result<(), EndpointError> {
    let mut all = load_usable(home)?;
    let tools = parse("tools", tools, ToolSupport::parse)?;
    let id = EndpointId::new(id).map_err(|_| err("notFound", "no such endpoint"))?;
    let slot = all
        .endpoints
        .iter_mut()
        .find(|e| e.id == id)
        .ok_or_else(|| err("notFound", "no such endpoint"))?;
    slot.tools = tools;
    endpoints::save(home, &all)?;
    Ok(())
}

fn home() -> Result<std::path::PathBuf, EndpointError> {
    Ok(serux_store::home::serux_home()?)
}

fn os_vault() -> Result<CredentialVault, EndpointError> {
    CredentialVault::os().map_err(credential_error)
}

#[tauri::command]
pub fn endpoint_list() -> Result<EndpointList, EndpointError> {
    list_in(&home()?)
}

#[tauri::command]
pub fn endpoint_save(input: EndpointInput) -> Result<EndpointView, EndpointError> {
    // Only open the credential store when the key changes: listing and editing
    // other fields must work on a machine where it is locked.
    let vault = os_vault().ok();
    save_in(&home()?, vault.as_ref(), input)
}

#[tauri::command]
pub fn endpoint_delete(id: String) -> Result<(), EndpointError> {
    delete_in(&home()?, &os_vault()?, &id)?;
    Ok(())
}

#[tauri::command]
pub fn endpoint_set_default(id: String) -> Result<(), EndpointError> {
    set_default_in(&home()?, &id)
}

/// The thinking-effort levels the settings window may offer for an endpoint's
/// `model`, lowest first; empty when the model takes none (DESIGN.md 4.10.3
/// `effort`). For `anthropic`, the model parameter table in `serux-llm` decides.
/// For `openai`, any non-empty model gets `low`, `medium`, `high` (the OpenAI
/// `reasoning_effort` values; DESIGN.md 4.10.2). Pure lookup: no file, key or
/// network is touched.
#[tauri::command]
pub fn endpoint_efforts(model: String, protocol: String) -> Vec<String> {
    let model = model.trim();
    if model.is_empty() {
        return Vec::new();
    }
    match protocol.trim() {
        "anthropic" => serux_llm::supported_efforts(model)
            .into_iter()
            .map(|e| e.as_str().to_owned())
            .collect(),
        "openai" => vec!["low".into(), "medium".into(), "high".into()],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::testutil::{mock_vault, temporary_vault, TempDir};

    const CANARY: &str = "CANARY-sk-endpoint-7f31";

    fn anthropic(name: &str) -> EndpointInput {
        EndpointInput {
            id: None,
            name: name.into(),
            protocol: "anthropic".into(),
            base_url: "https://api.anthropic.com".into(),
            model: "claude-opus-5-5".into(),
            location: "cloud".into(),
            effort: Some("high".into()),
            proxy: None,
            context_tokens: None,
            max_output_tokens: None,
            vision: false,
            key: KeyChange::Set(CANARY.into()),
        }
    }

    fn openai(name: &str) -> EndpointInput {
        EndpointInput {
            id: None,
            name: name.into(),
            protocol: "openai".into(),
            base_url: "http://127.0.0.1:8000/v1".into(),
            model: "qwen3".into(),
            location: "private".into(),
            effort: None,
            proxy: None,
            context_tokens: Some(32768),
            max_output_tokens: None,
            vision: false,
            key: KeyChange::Keep,
        }
    }

    fn file(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join("endpoints.toml")).unwrap_or_default()
    }

    fn json<T: serde::Serialize>(value: &T) -> String {
        serde_json::to_string(value).expect("json")
    }

    #[test]
    fn an_empty_home_lists_nothing_and_no_problem() {
        let dir = TempDir::new();
        let list = list_in(dir.path()).unwrap();
        assert!(list.endpoints.is_empty());
        assert_eq!(list.problem, None);
    }

    #[test]
    fn saving_a_new_endpoint_derives_its_id_and_stores_the_key_by_reference() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap();
        assert_eq!(saved.id, "my-claude");
        assert!(saved.has_key);
        assert!(saved.is_default, "the first endpoint becomes the default");
        assert_eq!(saved.tools, "yes", "an anthropic endpoint is not probed");
        assert!(file(&dir).contains("key_ref = \"cred://endpoint/my-claude\""));
        let reference =
            serux_store::meta::CredentialRef::parse("cred://endpoint/my-claude").unwrap();
        assert_eq!(
            vault.load(&reference).unwrap().as_slice(),
            CANARY.as_bytes()
        );
    }

    #[test]
    fn the_key_never_appears_in_the_file_the_list_the_saved_view_or_an_error() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap();
        let list = list_in(dir.path()).unwrap();
        assert!(!file(&dir).contains("CANARY"));
        assert!(!json(&saved).contains("CANARY"));
        assert!(!json(&list).contains("CANARY"));
        let mut bad = anthropic("Bad");
        bad.base_url = "http://not-loopback.example.com".into();
        let err = save_in(dir.path(), Some(&vault), bad).unwrap_err();
        assert!(!json(&err).contains("CANARY") && !format!("{err:?}").contains("CANARY"));
    }

    #[test]
    fn an_openai_endpoint_starts_with_unknown_tools_and_changing_its_address_resets_them() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), openai("Lab")).unwrap();
        assert_eq!(saved.tools, "unknown");
        set_tools_in(dir.path(), &saved.id, "yes").unwrap();

        let mut same = openai("Lab renamed");
        same.id = Some(saved.id.clone());
        assert_eq!(
            save_in(dir.path(), Some(&vault), same).unwrap().tools,
            "yes",
            "a rename keeps the probe result"
        );

        let mut moved = openai("Lab renamed");
        moved.id = Some(saved.id.clone());
        moved.base_url = "http://127.0.0.1:9000/v1".into();
        assert_eq!(
            save_in(dir.path(), Some(&vault), moved).unwrap().tools,
            "unknown",
            "a new address must be probed again"
        );
    }

    #[test]
    fn editing_without_a_key_change_keeps_the_saved_key_and_remove_deletes_it() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap();
        let reference =
            serux_store::meta::CredentialRef::parse("cred://endpoint/my-claude").unwrap();

        let mut edit = anthropic("My Claude");
        edit.id = Some(saved.id.clone());
        edit.model = "claude-sonnet-5-5".into();
        edit.key = KeyChange::Keep;
        let after = save_in(dir.path(), Some(&vault), edit.clone()).unwrap();
        assert!(after.has_key && vault.exists(&reference).unwrap());
        assert_eq!(after.model, "claude-sonnet-5-5");

        edit.key = KeyChange::Remove;
        let after = save_in(dir.path(), Some(&vault), edit).unwrap();
        assert!(!after.has_key && !vault.exists(&reference).unwrap());
        assert!(!file(&dir).contains("key_ref"));
    }

    #[test]
    fn replacing_a_key_overwrites_the_old_one() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap();
        let mut edit = anthropic("My Claude");
        edit.id = Some(saved.id);
        edit.key = KeyChange::Set("CANARY-second".into());
        save_in(dir.path(), Some(&vault), edit).unwrap();
        let reference =
            serux_store::meta::CredentialRef::parse("cred://endpoint/my-claude").unwrap();
        assert_eq!(vault.load(&reference).unwrap().as_slice(), b"CANARY-second");
    }

    #[test]
    fn a_credential_store_that_cannot_keep_keys_refuses_and_writes_nothing() {
        let (dir, vault) = (TempDir::new(), temporary_vault());
        let err = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap_err();
        assert_eq!(err.code, "notPersistent");
        assert_eq!(file(&dir), "", "no endpoint without its key");
    }

    #[test]
    fn an_invalid_endpoint_is_refused_with_a_reason_naming_the_key_and_nothing_is_stored() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let mut bad = anthropic("Bad");
        bad.effort = Some("ultra".into());
        let err = save_in(dir.path(), Some(&vault), bad).unwrap_err();
        assert_eq!(err.code, "invalid");
        assert!(err.message.contains("effort"), "{}", err.message);
        assert_eq!(file(&dir), "");
        let reference = serux_store::meta::CredentialRef::parse("cred://endpoint/bad").unwrap();
        assert!(
            !vault.exists(&reference).unwrap(),
            "a refused save leaves no key behind"
        );
    }

    #[test]
    fn deleting_removes_the_endpoint_its_key_and_its_default() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let saved = save_in(dir.path(), Some(&vault), anthropic("My Claude")).unwrap();
        delete_in(dir.path(), &vault, &saved.id).unwrap();
        let list = list_in(dir.path()).unwrap();
        assert!(list.endpoints.is_empty() && list.default.is_none());
        let reference =
            serux_store::meta::CredentialRef::parse("cred://endpoint/my-claude").unwrap();
        assert!(!vault.exists(&reference).unwrap());
        assert_eq!(
            delete_in(dir.path(), &vault, &saved.id).unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn the_default_can_be_moved_and_only_to_an_endpoint_that_exists() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let first = save_in(dir.path(), Some(&vault), anthropic("First")).unwrap();
        let second = save_in(dir.path(), Some(&vault), openai("Second")).unwrap();
        assert!(first.is_default && !second.is_default);
        set_default_in(dir.path(), &second.id).unwrap();
        let list = list_in(dir.path()).unwrap();
        assert_eq!(list.default.as_deref(), Some("second"));
        assert!(
            list.endpoints
                .iter()
                .find(|e| e.id == "second")
                .unwrap()
                .is_default
        );
        assert_eq!(
            set_default_in(dir.path(), "ghost").unwrap_err().code,
            "notFound"
        );
    }

    #[test]
    fn a_file_the_person_broke_by_hand_is_reported_and_never_overwritten() {
        let (dir, vault) = (TempDir::new(), mock_vault());
        let broken = "schema_version = 1\n[[endpoint]]\nid = \"x\"\n";
        std::fs::write(dir.path().join("endpoints.toml"), broken).unwrap();
        let list = list_in(dir.path()).unwrap();
        assert!(list.endpoints.is_empty());
        assert!(list.problem.is_some());
        assert_eq!(
            save_in(dir.path(), Some(&vault), anthropic("New"))
                .unwrap_err()
                .code,
            "fileProblem"
        );
        assert_eq!(
            delete_in(dir.path(), &vault, "x").unwrap_err().code,
            "fileProblem"
        );
        assert_eq!(
            set_default_in(dir.path(), "x").unwrap_err().code,
            "fileProblem"
        );
        assert_eq!(file(&dir), broken);
    }

    #[test]
    fn errors_name_no_path_and_the_view_has_no_key_field() {
        let dir = TempDir::new();
        let ghost = dir.path().join("no-such-home");
        // A home that cannot be read as a file.
        std::fs::create_dir_all(ghost.join("endpoints.toml")).unwrap();
        let err = list_in(&ghost).unwrap_err();
        assert_eq!(err.code, "storage");
        assert!(!err.message.contains("no-such-home"), "{}", err.message);
        let shown = json(&EndpointView::sample());
        assert!(!shown.to_lowercase().contains("secret") && !shown.contains("keyRef"));
    }

    #[test]
    fn without_a_credential_store_only_a_save_that_leaves_the_key_alone_works() {
        let dir = TempDir::new();
        let saved = save_in(dir.path(), Some(&mock_vault()), anthropic("My Claude")).unwrap();
        let mut edit = anthropic("My Claude");
        edit.id = Some(saved.id);
        edit.key = KeyChange::Keep;
        edit.model = "claude-sonnet-5-5".into();
        assert_eq!(
            save_in(dir.path(), None, edit.clone()).unwrap().model,
            "claude-sonnet-5-5"
        );
        edit.key = KeyChange::Set("x".into());
        assert_eq!(
            save_in(dir.path(), None, edit).unwrap_err().code,
            "credentialStore"
        );
    }

    #[test]
    fn the_effort_levels_offered_follow_the_model_and_protocol() {
        assert_eq!(
            endpoint_efforts("claude-opus-5-5".into(), "anthropic".into()),
            ["low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(
            endpoint_efforts(" claude-sonnet-4-6@20260101 ".into(), "anthropic".into()),
            ["low", "medium", "high", "max"]
        );
        assert!(endpoint_efforts("claude-haiku-4-5".into(), "anthropic".into()).is_empty());
        // OpenAI-compatible endpoints always offer low/medium/high.
        assert_eq!(
            endpoint_efforts("qwen3".into(), "openai".into()),
            ["low", "medium", "high"]
        );
        assert_eq!(
            endpoint_efforts("deepseek-r1".into(), "openai".into()),
            ["low", "medium", "high"]
        );
        // Empty model returns nothing regardless of protocol.
        assert!(endpoint_efforts(String::new(), "anthropic".into()).is_empty());
        assert!(endpoint_efforts(String::new(), "openai".into()).is_empty());
    }

    #[test]
    fn every_effort_level_offered_can_be_saved() {
        for level in endpoint_efforts("claude-opus-5-5".into(), "anthropic".into()) {
            assert!(Effort::parse(&level).is_some(), "{level}");
        }
        for level in endpoint_efforts("qwen3".into(), "openai".into()) {
            assert!(Effort::parse(&level).is_some(), "{level}");
        }
    }

    #[test]
    fn a_key_input_is_never_printed_by_debug() {
        let shown = format!("{:?}", anthropic("My Claude"));
        assert!(!shown.contains("CANARY"), "{shown}");
    }
}
