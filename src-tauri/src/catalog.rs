//! Device and tag commands (T21, T22). Wiring only: the rules live in
//! `serux-store`. This module holds both books behind one lock, saves after
//! every change, and turns results into the shapes the UI reads.
//!
//! The UI speaks camelCase (`modelNo`), the files speak snake_case (`model_no`).

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serux_store::device::{AiSettings, Device, DeviceBook, DeviceInput};
use serux_store::login_password::LoginTarget;
use serux_store::meta::{DeviceSnapshot, TagSnapshot};
use serux_store::ssh_password::SshTarget;
use serux_store::tags::{Tag, TagBook, TagColor};
use serux_types::ids::{DeviceId, TagId};
use time::OffsetDateTime;

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CatalogError {
    pub message: String,
}

impl CatalogError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<serux_store::StoreError> for CatalogError {
    fn from(e: serux_store::StoreError) -> Self {
        // Input and lookup errors are the user's to fix, so they are shown as
        // written. Anything touching the disk is reduced to a fixed sentence,
        // because the text of an I/O error contains file paths.
        match e {
            serux_store::StoreError::InvalidInput(_) | serux_store::StoreError::NotFound(_) => {
                Self::new(e.to_string())
            }
            _ => Self::new("could not read or save the device list"),
        }
    }
}

/// What the form sends. camelCase on the wire.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceForm {
    pub name: String,
    #[serde(default)]
    pub model_no: Option<String>,
    #[serde(default)]
    pub hardware_version: Option<String>,
    #[serde(default)]
    pub software_version: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// What the UI reads back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub model_no: Option<String>,
    pub hardware_version: Option<String>,
    pub software_version: Option<String>,
    pub tags: Vec<String>,
    /// Chosen model endpoint; `None` means the global default (F-DEV-07).
    pub endpoint: Option<String>,
    pub redaction_off: Vec<String>,
    pub custom_terms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TagView {
    pub id: String,
    pub name: String,
    pub color: TagColor,
    pub devices_using: usize,
    pub custom_terms: Vec<String>,
}

/// Everything the device screen needs in one reply.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub devices: Vec<DeviceView>,
    pub tags: Vec<TagView>,
    pub model_suggestions: Vec<String>,
    pub hardware_version_suggestions: Vec<String>,
    pub software_version_suggestions: Vec<String>,
}

pub struct CatalogState {
    home: PathBuf,
    inner: Mutex<Books>,
}

struct Books {
    devices: DeviceBook,
    tags: TagBook,
}

impl CatalogState {
    /// Load both books from `home`. A file that cannot be read is an error, so
    /// the app does not start with an empty list and then overwrite the real one.
    pub fn open(home: PathBuf) -> Result<Self, CatalogError> {
        let devices = DeviceBook::load(&home)?;
        let tags = TagBook::load(&home)?;
        Ok(Self {
            home,
            inner: Mutex::new(Books { devices, tags }),
        })
    }

    pub fn catalog(&self) -> Catalog {
        catalog_of(&self.lock())
    }

    /// What a session file keeps about a device: its names as they are now. A
    /// tag renamed later does not change an old session (ADR-0041).
    pub fn snapshot_of(&self, id: &str) -> Result<DeviceSnapshot, CatalogError> {
        let id = parse_device(id)?;
        let books = self.lock();
        let device = books
            .devices
            .get(&id)
            .ok_or_else(|| CatalogError::new("device not found"))?;
        let tags = device
            .tags
            .iter()
            // A tag deleted while the device still named it has no name to keep.
            .filter_map(|t| books.tags.get(t))
            .map(|t| TagSnapshot {
                id: t.id.clone(),
                name: t.name.clone(),
            })
            .collect();
        Ok(DeviceSnapshot {
            id: device.id.clone(),
            name: device.name.clone(),
            model_no: device.model_no.clone(),
            software_version: device.software_version.clone(),
            tags,
        })
    }

    pub fn create_device(&self, form: DeviceForm) -> Result<Catalog, CatalogError> {
        self.change(|books| {
            let input = input_from(&books.tags, form)?;
            books.devices.create(input)?;
            Ok(())
        })
    }

    pub fn update_device(&self, id: &str, form: DeviceForm) -> Result<Catalog, CatalogError> {
        let id = parse_device(id)?;
        self.change(|books| {
            let input = input_from(&books.tags, form)?;
            books.devices.update(&id, input)?;
            Ok(())
        })
    }

    pub fn delete_device(&self, id: &str) -> Result<Catalog, CatalogError> {
        let id = parse_device(id)?;
        self.change(|books| books.devices.delete(&id).map(|_| ()).map_err(Into::into))
    }

    pub fn create_tag(&self, name: &str, color: Option<TagColor>) -> Result<Catalog, CatalogError> {
        self.change(|books| {
            books.tags.create(name, color, OffsetDateTime::now_utc())?;
            Ok(())
        })
    }

    pub fn rename_tag(&self, id: &str, name: &str) -> Result<Catalog, CatalogError> {
        let id = parse_tag(id)?;
        self.change(|books| books.tags.rename(&id, name).map(|_| ()).map_err(Into::into))
    }

    pub fn set_tag_color(&self, id: &str, color: TagColor) -> Result<Catalog, CatalogError> {
        let id = parse_tag(id)?;
        self.change(|books| {
            books
                .tags
                .set_color(&id, color)
                .map(|_| ())
                .map_err(Into::into)
        })
    }

    /// How many devices carry the tag. The UI asks before deleting (AC-54).
    pub fn tag_delete_impact(&self, id: &str) -> Result<usize, CatalogError> {
        let id = parse_tag(id)?;
        let books = self.lock();
        Ok(books.tags.impact_of_delete(&id, &books.devices))
    }

    /// Delete the tag and take it off every device that carried it.
    pub fn delete_tag(&self, id: &str) -> Result<Catalog, CatalogError> {
        let id = parse_tag(id)?;
        self.change(|books| {
            books.tags.delete(&id)?;
            books.devices.remove_tag_everywhere(&id);
            Ok(())
        })
    }

    /// Picker rows for `query`, in picker order, and whether to offer "create".
    pub fn search_tags(&self, query: &str) -> TagSearch {
        let books = self.lock();
        TagSearch {
            tags: books
                .tags
                .search(query, &books.devices)
                .into_iter()
                .map(|c| tag_view(&c.tag, c.devices_using))
                .collect(),
            offer_create: books.tags.offers_create(query),
        }
    }

    /// A copy of one device's profile, for the egress checks.
    pub fn device(&self, id: &str) -> Result<Device, CatalogError> {
        let id = parse_device(id)?;
        let books = self.lock();
        let device = books.devices.get(&id);
        device
            .cloned()
            .ok_or_else(|| CatalogError::new(format!("device {id} is not in the list")))
    }

    /// The custom words stored for one device: its own plus its customer
    /// tags' (F-DEV-07), without repeats. Kept on disk only: since 2026-11-24
    /// the redactor does not use them (DESIGN.md 4.11).
    pub fn custom_terms_of(&self, id: &str) -> Result<Vec<String>, CatalogError> {
        let id = parse_device(id)?;
        let books = self.lock();
        let device = books
            .devices
            .get(&id)
            .ok_or_else(|| CatalogError::new(format!("device {id} is not in the list")))?;
        let mut terms = device.custom_terms.clone();
        for tag in device.tags.iter().filter_map(|t| books.tags.get(t)) {
            for term in &tag.custom_terms {
                if !terms.contains(term) {
                    terms.push(term.clone());
                }
            }
        }
        Ok(terms)
    }

    /// Replace one device's AI settings (endpoint, switched-off categories, words).
    pub fn set_device_ai(&self, id: &str, settings: AiSettings) -> Result<Catalog, CatalogError> {
        let id = parse_device(id)?;
        self.change(|b| {
            b.devices
                .set_ai_settings(&id, settings)
                .map(|_| ())
                .map_err(Into::into)
        })
    }

    /// The person agreed to use a search service on this device (DESIGN.md
    /// 4.9.14). One record per service; asking again replaces it.
    pub fn record_web_consent(
        &self,
        id: &str,
        provider: &str,
        at: &str,
    ) -> Result<Catalog, CatalogError> {
        let id = parse_device(id)?;
        let provider = serux_types::ids::SearchId::new(provider)
            .map_err(|e| CatalogError::new(e.to_string()))?;
        self.change(|b| {
            b.devices
                .record_web_consent(&id, &provider, at)
                .map_err(Into::into)
        })
    }

    /// Replace one customer tag's custom words.
    pub fn set_tag_terms(&self, id: &str, terms: Vec<String>) -> Result<Catalog, CatalogError> {
        let id = parse_tag(id)?;
        self.change(|b| {
            b.tags
                .set_custom_terms(&id, terms)
                .map(|_| ())
                .map_err(Into::into)
        })
    }

    /// Ids of the devices that carry `tag`.
    pub fn devices_with_tag(&self, tag: &str) -> Result<Vec<String>, CatalogError> {
        let tag = parse_tag(tag)?;
        let books = self.lock();
        Ok(books
            .devices
            .list()
            .iter()
            .filter(|d| d.tags.contains(&tag))
            .map(|d| d.id.to_string())
            .collect())
    }

    /// The targets whose SSH password was saved on this device (ADR-0050).
    pub fn ssh_passwords_of(&self, id: &DeviceId) -> Result<Vec<SshTarget>, CatalogError> {
        self.lock()
            .devices
            .get(id)
            .map(|d| d.ssh_passwords.clone())
            .ok_or_else(|| CatalogError::new("device not found"))
    }

    /// Whether the password for `target` was saved on this device.
    pub fn has_ssh_password(&self, id: &DeviceId, target: &SshTarget) -> bool {
        self.lock().devices.has_ssh_password(id, target)
    }

    /// Note a saved password in `devices.json`. Written before it is kept, so a
    /// failed write leaves the index as it was.
    pub fn add_ssh_password(&self, id: &DeviceId, target: &SshTarget) -> Result<(), CatalogError> {
        self.change(|books| {
            books.devices.add_ssh_password(id, target)?;
            Ok(())
        })
        .map(|_| ())
    }

    /// Keep a rule on a device, in `devices.json` (DESIGN.md 4.8.3). Written before
    /// it is kept, so a failed write leaves the rules as they were.
    pub fn add_device_rule(
        &self,
        id: &DeviceId,
        rule: serux_store::rules::StoredRule,
    ) -> Result<(), CatalogError> {
        self.change(|books| {
            books.devices.add_rule(id, rule)?;
            Ok(())
        })
        .map(|_| ())
    }

    /// Drop a rule of a device, in `devices.json`. `Ok(false)` when it has no
    /// such rule.
    pub fn remove_device_rule(&self, id: &DeviceId, rule_id: &str) -> Result<bool, CatalogError> {
        let mut gone = false;
        self.change(|books| {
            gone = books.devices.remove_rule(id, rule_id)?;
            Ok(())
        })?;
        Ok(gone)
    }

    /// Forget a saved password in `devices.json`.
    pub fn remove_ssh_password(
        &self,
        id: &DeviceId,
        target: &SshTarget,
    ) -> Result<(), CatalogError> {
        self.change(|books| {
            books.devices.remove_ssh_password(id, target)?;
            Ok(())
        })
        .map(|_| ())
    }

    /// Every saved target of every device, with its device.
    pub fn all_ssh_passwords(&self) -> Vec<(DeviceId, SshTarget)> {
        self.lock().devices.all_ssh_passwords()
    }

    /// The users whose serial login password was saved on this device (ADR-0051).
    pub fn login_passwords_of(&self, id: &DeviceId) -> Result<Vec<LoginTarget>, CatalogError> {
        self.lock()
            .devices
            .get(id)
            .map(|d| d.login_passwords.clone())
            .ok_or_else(|| CatalogError::new("device not found"))
    }

    /// Whether the login password of `target` was saved on this device.
    pub fn has_login_password(&self, id: &DeviceId, target: &LoginTarget) -> bool {
        self.lock().devices.has_login_password(id, target)
    }

    /// Note a saved login password in `devices.json`. Written before it is kept, so
    /// a failed write leaves the index as it was.
    pub fn add_login_password(
        &self,
        id: &DeviceId,
        target: &LoginTarget,
    ) -> Result<(), CatalogError> {
        self.change(|books| {
            books.devices.add_login_password(id, target)?;
            Ok(())
        })
        .map(|_| ())
    }

    /// Forget a saved login password in `devices.json`.
    pub fn remove_login_password(
        &self,
        id: &DeviceId,
        target: &LoginTarget,
    ) -> Result<(), CatalogError> {
        self.change(|books| {
            books.devices.remove_login_password(id, target)?;
            Ok(())
        })
        .map(|_| ())
    }

    /// Every saved login target of every device, with its device.
    pub fn all_login_passwords(&self) -> Vec<(DeviceId, LoginTarget)> {
        self.lock()
            .devices
            .list()
            .iter()
            .flat_map(|d| d.login_passwords.iter().map(|t| (d.id.clone(), t.clone())))
            .collect()
    }

    /// Apply `edit` to a copy, save the copy, and only then keep it. If the edit
    /// is refused or the disk write fails, the list on screen stays what it was
    /// and nothing half-saved is shown.
    fn change(
        &self,
        edit: impl FnOnce(&mut Books) -> Result<(), CatalogError>,
    ) -> Result<Catalog, CatalogError> {
        let mut books = self.lock();
        let mut draft = Books {
            devices: books.devices.clone(),
            tags: books.tags.clone(),
        };
        edit(&mut draft)?;
        // Tags first: a device never points at a tag that is not on disk.
        draft.tags.save(&self.home)?;
        draft.devices.save(&self.home)?;
        *books = draft;
        Ok(catalog_of(&books))
    }

    fn lock(&self) -> MutexGuard<'_, Books> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn parse_device(id: &str) -> Result<DeviceId, CatalogError> {
    DeviceId::new(id).map_err(|e| CatalogError::new(format!("invalid device id: {e}")))
}

fn parse_tag(id: &str) -> Result<TagId, CatalogError> {
    TagId::new(id).map_err(|e| CatalogError::new(format!("invalid tag id: {e}")))
}

/// Turn the form into store input, checking that every tag is in the library.
fn input_from(tags: &TagBook, form: DeviceForm) -> Result<DeviceInput, CatalogError> {
    let mut ids = Vec::new();
    for raw in &form.tags {
        let id = parse_tag(raw)?;
        if tags.get(&id).is_none() {
            return Err(CatalogError::new(format!(
                "tag {raw:?} is not in the tag library"
            )));
        }
        ids.push(id);
    }
    Ok(DeviceInput {
        name: form.name,
        model_no: form.model_no,
        hardware_version: form.hardware_version,
        software_version: form.software_version,
        tags: ids,
    })
}

fn device_view(d: &Device) -> DeviceView {
    DeviceView {
        id: d.id.to_string(),
        name: d.name.clone(),
        model_no: d.model_no.clone(),
        hardware_version: d.hardware_version.clone(),
        software_version: d.software_version.clone(),
        tags: d.tags.iter().map(ToString::to_string).collect(),
        endpoint: d.endpoint.as_ref().map(ToString::to_string),
        redaction_off: d.effective_redaction_off(),
        custom_terms: d.custom_terms.clone(),
    }
}

fn tag_view(t: &Tag, devices_using: usize) -> TagView {
    TagView {
        id: t.id.to_string(),
        name: t.name.clone(),
        color: t.color,
        devices_using,
        custom_terms: t.custom_terms.clone(),
    }
}

fn catalog_of(books: &Books) -> Catalog {
    Catalog {
        devices: books.devices.list().iter().map(device_view).collect(),
        tags: books
            .tags
            .list()
            .iter()
            .map(|t| tag_view(t, books.devices.tag_use_count(&t.id)))
            .collect(),
        model_suggestions: books.devices.model_suggestions(),
        hardware_version_suggestions: books.devices.hardware_version_suggestions(),
        software_version_suggestions: books.devices.software_version_suggestions(),
    }
}

/// Tauri commands. They only forward to `CatalogState`.
mod commands {
    use super::*;
    use tauri::State;

    #[tauri::command]
    pub fn catalog_get(state: State<'_, CatalogState>) -> Catalog {
        state.catalog()
    }

    #[tauri::command]
    pub fn device_create(
        form: DeviceForm,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        state.create_device(form)
    }

    #[tauri::command]
    pub fn device_update(
        id: String,
        form: DeviceForm,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        state.update_device(&id, form)
    }

    #[tauri::command]
    pub fn device_delete(
        id: String,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        // Its saved SSH passwords go first; one that cannot be deleted keeps the
        // device, so no password is left behind without an entry (ADR-0050 S7).
        let device = parse_device(&id)?;
        if !state.ssh_passwords_of(&device)?.is_empty() {
            let store = crate::ssh_password::system_store()
                .ok_or_else(|| CatalogError::new("no credential store"))?;
            crate::ssh_password::delete_device_passwords(&state, &*store, &device)
                .map_err(CatalogError::new)?;
        }
        // The same for the saved serial logins (ADR-0051 L6).
        if !state.login_passwords_of(&device)?.is_empty() {
            let store = crate::ssh_password::system_store()
                .ok_or_else(|| CatalogError::new("no credential store"))?;
            crate::serial_login::delete_device_logins(&state, &*store, &device)
                .map_err(CatalogError::new)?;
        }
        state.delete_device(&id)
    }

    #[tauri::command]
    pub fn tag_create(
        name: String,
        color: Option<TagColor>,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        state.create_tag(&name, color)
    }

    #[tauri::command]
    pub fn tag_rename(
        id: String,
        name: String,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        state.rename_tag(&id, &name)
    }

    #[tauri::command]
    pub fn tag_set_color(
        id: String,
        color: TagColor,
        state: State<'_, CatalogState>,
    ) -> Result<Catalog, CatalogError> {
        state.set_tag_color(&id, color)
    }

    #[tauri::command]
    pub fn tag_delete_impact(
        id: String,
        state: State<'_, CatalogState>,
    ) -> Result<usize, CatalogError> {
        state.tag_delete_impact(&id)
    }

    #[tauri::command]
    pub fn tag_delete(id: String, state: State<'_, CatalogState>) -> Result<Catalog, CatalogError> {
        state.delete_tag(&id)
    }

    #[tauri::command]
    pub fn tag_search(query: String, state: State<'_, CatalogState>) -> TagSearch {
        state.search_tags(&query)
    }
}

pub use commands::*;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TagSearch {
    pub tags: Vec<TagView>,
    pub offer_create: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway data directory under the OS temp dir, removed on drop.
    struct Home(PathBuf);

    impl Home {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!("serux-cat-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Home(path)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn form(name: &str) -> DeviceForm {
        DeviceForm {
            name: name.into(),
            ..DeviceForm::default()
        }
    }

    fn state(home: &Home) -> CatalogState {
        CatalogState::open(home.0.clone()).unwrap()
    }

    #[test]
    fn a_device_snapshot_carries_the_names_the_session_file_will_keep() {
        let home = Home::new("snapshot");
        let c = state(&home);
        c.create_tag("帕西尼", None).unwrap();
        let tag = c.catalog().tags[0].id.clone();
        c.create_device(DeviceForm {
            name: "N60-A1D1".into(),
            model_no: Some("N60".into()),
            software_version: Some("JetPack 7.1".into()),
            tags: vec![tag.clone()],
            ..DeviceForm::default()
        })
        .unwrap();
        let id = c.catalog().devices[0].id.clone();

        let snap = c.snapshot_of(&id).unwrap();

        assert_eq!(snap.id.as_str(), id);
        assert_eq!(snap.name, "N60-A1D1");
        assert_eq!(snap.model_no.as_deref(), Some("N60"));
        assert_eq!(snap.software_version.as_deref(), Some("JetPack 7.1"));
        assert_eq!(snap.tags.len(), 1);
        assert_eq!(snap.tags[0].id.as_str(), tag);
        assert_eq!(
            snap.tags[0].name, "帕西尼",
            "the name at the time, not a reference"
        );
    }

    #[test]
    fn a_device_without_tags_or_model_still_snapshots() {
        let home = Home::new("snapshot-bare");
        let c = state(&home);
        c.create_device(form("Bare")).unwrap();
        let id = c.catalog().devices[0].id.clone();

        let snap = c.snapshot_of(&id).unwrap();

        assert!(snap.tags.is_empty() && snap.model_no.is_none() && snap.software_version.is_none());
    }

    #[test]
    fn an_unknown_or_malformed_device_id_is_an_error_not_a_panic() {
        let home = Home::new("snapshot-missing");
        let c = state(&home);

        assert!(c.snapshot_of("no-such-device").is_err());
        assert!(c.snapshot_of("Not A Slug!").is_err());
        assert!(c.snapshot_of("").is_err());
    }

    #[test]
    fn a_fresh_home_gives_an_empty_catalog() {
        let home = Home::new("fresh");
        let c = state(&home).catalog();

        assert!(c.devices.is_empty() && c.tags.is_empty());
    }

    #[test]
    fn a_device_with_only_a_name_is_saved_and_survives_a_restart() {
        // AC-60, and the first half of the C4 manual check.
        let home = Home::new("name-only");
        state(&home).create_device(form("Thor A")).unwrap();

        let after = state(&home).catalog();

        assert_eq!(after.devices.len(), 1);
        assert_eq!(after.devices[0].name, "Thor A");
        assert_eq!(after.devices[0].id, "thor-a");
        assert_eq!(after.devices[0].model_no, None);
    }

    #[test]
    fn a_device_with_a_model_and_two_tags_survives_a_restart() {
        // The second half of the C4 manual check.
        let home = Home::new("two-tags");
        let s = state(&home);
        s.create_tag("ACME", None).unwrap();
        s.create_tag("Globex", None).unwrap();
        s.create_device(DeviceForm {
            name: "Orin B".into(),
            model_no: Some("N60".into()),
            software_version: Some("JetPack 7.1".into()),
            tags: vec!["acme".into(), "globex".into()],
            ..DeviceForm::default()
        })
        .unwrap();

        let after = state(&home).catalog();

        assert_eq!(after.devices[0].model_no.as_deref(), Some("N60"));
        assert_eq!(after.devices[0].tags, ["acme", "globex"]);
        assert_eq!(after.tags.len(), 2);
    }

    #[test]
    fn a_device_cannot_use_a_tag_that_is_not_in_the_library() {
        let home = Home::new("ghost-tag");
        let s = state(&home);

        let result = s.create_device(DeviceForm {
            name: "X".into(),
            tags: vec!["ghost".into()],
            ..DeviceForm::default()
        });

        assert!(result.is_err());
        assert!(s.catalog().devices.is_empty());
    }

    #[test]
    fn a_tag_id_that_is_not_a_valid_id_is_refused_without_panicking() {
        let home = Home::new("bad-id");
        let s = state(&home);

        assert!(s
            .create_device(DeviceForm {
                name: "X".into(),
                tags: vec!["Not Valid".into()],
                ..DeviceForm::default()
            })
            .is_err());
        assert!(s.rename_tag("Not Valid", "x").is_err());
        assert!(s.delete_device("../etc").is_err());
    }

    #[test]
    fn a_new_tag_is_in_the_picker_straight_away_and_after_a_restart() {
        // AC-54.
        let home = Home::new("tag-persist");
        state(&home).create_tag("ACME", None).unwrap();

        assert_eq!(state(&home).search_tags("ac").tags[0].name, "ACME");
    }

    #[test]
    fn the_tag_colour_survives_a_restart() {
        let home = Home::new("colour");
        let s = state(&home);
        s.create_tag("ACME", Some(TagColor::STEEL)).unwrap();
        s.set_tag_color("acme", TagColor::SAND).unwrap();

        assert_eq!(state(&home).catalog().tags[0].color, TagColor::SAND);
    }

    #[test]
    fn deleting_a_used_tag_reports_the_impact_first_and_then_clears_it_from_devices() {
        // AC-54: ask before deleting a referenced tag.
        let home = Home::new("tag-delete");
        let s = state(&home);
        s.create_tag("ACME", None).unwrap();
        for n in ["A", "B"] {
            s.create_device(DeviceForm {
                name: n.into(),
                tags: vec!["acme".into()],
                ..DeviceForm::default()
            })
            .unwrap();
        }
        s.create_device(form("C")).unwrap();

        assert_eq!(s.tag_delete_impact("acme").unwrap(), 2);
        let after = s.delete_tag("acme").unwrap();

        assert!(after.tags.is_empty());
        assert!(after.devices.iter().all(|d| d.tags.is_empty()));
        assert!(
            state(&home)
                .catalog()
                .devices
                .iter()
                .all(|d| d.tags.is_empty()),
            "also on disk"
        );
    }

    #[test]
    fn renaming_a_tag_shows_the_new_name_on_the_picker() {
        let home = Home::new("tag-rename");
        let s = state(&home);
        s.create_tag("ACME", None).unwrap();
        s.rename_tag("acme", "ACME Holdings").unwrap();

        let tags = s.search_tags("holdings").tags;

        assert_eq!(
            (tags[0].id.as_str(), tags[0].name.as_str()),
            ("acme", "ACME Holdings")
        );
    }

    #[test]
    fn the_picker_reports_the_use_count_and_offers_create_only_for_a_new_name() {
        let home = Home::new("picker");
        let s = state(&home);
        s.create_tag("ACME", None).unwrap();
        s.create_device(DeviceForm {
            name: "A".into(),
            tags: vec!["acme".into()],
            ..DeviceForm::default()
        })
        .unwrap();

        let exact = s.search_tags("acme");
        let fresh = s.search_tags("Initech");

        assert_eq!(exact.tags[0].devices_using, 1);
        assert!(!exact.offer_create);
        assert!(fresh.tags.is_empty() && fresh.offer_create);
        assert!(!s.search_tags("").offer_create);
    }

    #[test]
    fn suggestions_come_from_devices_already_saved() {
        let home = Home::new("suggest");
        let s = state(&home);
        s.create_device(DeviceForm {
            name: "A".into(),
            model_no: Some("N60".into()),
            hardware_version: Some("A1.0".into()),
            software_version: Some("JP 7.1".into()),
            ..DeviceForm::default()
        })
        .unwrap();

        let c = s.catalog();

        assert_eq!(c.model_suggestions, ["N60"]);
        assert_eq!(c.hardware_version_suggestions, ["A1.0"]);
        assert_eq!(c.software_version_suggestions, ["JP 7.1"]);
        assert_eq!(c.devices[0].hardware_version.as_deref(), Some("A1.0"));
    }

    #[test]
    fn renaming_a_device_keeps_its_id_through_the_command_layer() {
        let home = Home::new("dev-rename");
        let s = state(&home);
        s.create_device(form("Thor A")).unwrap();
        let after = s.update_device("thor-a", form("Orin B")).unwrap();

        assert_eq!(
            (after.devices[0].id.as_str(), after.devices[0].name.as_str()),
            ("thor-a", "Orin B")
        );
    }

    #[test]
    fn a_device_rule_is_kept_on_disk_and_a_second_one_replaces_it() {
        use serux_store::rules::StoredRule;
        use serux_types::permission::RuleDecision;
        let home = Home::new("dev-rule");
        let s = state(&home);
        s.create_device(form("Thor A")).unwrap();
        let rule = |pattern: &str| StoredRule {
            id: "device-allow-mkdir".to_owned(),
            decision: RuleDecision::Allow,
            console: Some("linux_shell".to_owned()),
            pattern: pattern.to_owned(),
            note: None,
        };
        let id = DeviceId::new("thor-a").unwrap();
        s.add_device_rule(&id, rule("mkdir *")).unwrap();
        s.add_device_rule(&id, rule("mkdir *")).unwrap();

        let reopened = state(&home);
        let rules = reopened.device("thor-a").unwrap().rules;
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].pattern, "mkdir *");
    }

    #[test]
    fn a_refused_change_is_not_written_to_disk() {
        let home = Home::new("refused");
        let s = state(&home);
        s.create_device(form("Thor A")).unwrap();
        let before = std::fs::read(home.0.join("devices.json")).unwrap();

        assert!(s.create_device(form("   ")).is_err());

        assert_eq!(std::fs::read(home.0.join("devices.json")).unwrap(), before);
    }

    #[test]
    fn a_failed_save_leaves_the_in_memory_list_as_it_was() {
        // If the disk write fails, the screen must not show a device that is not saved.
        let home = Home::new("save-fails");
        let s = state(&home);
        s.create_device(form("Thor A")).unwrap();
        std::fs::remove_dir_all(&home.0).unwrap();

        assert!(s.create_device(form("Orin B")).is_err());

        assert_eq!(s.catalog().devices.len(), 1);
    }

    #[test]
    fn a_disk_error_does_not_leak_a_path_to_the_ui() {
        let home = Home::new("no-leak");
        let s = state(&home);
        std::fs::remove_dir_all(&home.0).unwrap();

        let err = s.create_device(form("Thor A")).unwrap_err();

        assert!(!err.message.contains("serux-cat"), "{}", err.message);
        assert!(!err.message.contains(home.0.to_str().unwrap()));
    }

    #[test]
    fn an_unreadable_devices_file_stops_open_instead_of_starting_empty() {
        let home = Home::new("corrupt");
        std::fs::write(home.0.join("devices.json"), "not json").unwrap();

        assert!(CatalogState::open(home.0.clone()).is_err());
    }

    #[test]
    fn the_wire_format_is_camel_case() {
        let home = Home::new("wire");
        let s = state(&home);
        s.create_device(DeviceForm {
            name: "A".into(),
            model_no: Some("N60".into()),
            ..DeviceForm::default()
        })
        .unwrap();

        let json = serde_json::to_value(s.catalog()).unwrap();

        assert_eq!(json["devices"][0]["modelNo"], "N60");
        assert!(json["devices"][0].get("model_no").is_none());
        assert!(json.get("modelSuggestions").is_some());
        let form: DeviceForm =
            serde_json::from_str(r#"{"name":"x","modelNo":"N1","softwareVersion":"v","tags":[]}"#)
                .unwrap();
        assert_eq!(form.model_no.as_deref(), Some("N1"));
    }
}
