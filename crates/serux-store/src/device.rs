//! Device profiles in `<SERUX_HOME>/devices.json` (F-DEV-01, AC-60).
//!
//! Only the name is required. Model, software version and tags may be left
//! empty. The `id` is made from the name once, then never changes, because
//! session directories, connection IDs and credential references all point at
//! it. Permission mode, model endpoint and data-egress policy are not stored
//! in v0.1 (spec): a file that carries them is still read, and they are dropped.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{is_reserved_id_word, DeviceId, TagId, SLUG_MAX_LEN};

use crate::json_file::{read_json, write_json};
use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const DEVICES_FILE: &str = "devices.json";
/// Format version written today.
pub const DEVICES_SCHEMA: u32 = 1;
/// Longest accepted name, in characters.
pub const NAME_MAX_CHARS: usize = 80;

/// What the user types in the form. Everything but `name` is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceInput {
    pub name: String,
    pub model_no: Option<String>,
    pub software_version: Option<String>,
    pub tags: Vec<TagId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_no: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_version: Option<String>,
    #[serde(default)]
    pub tags: Vec<TagId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DevicesFile {
    schema_version: u32,
    #[serde(default)]
    devices: Vec<Device>,
}

/// All devices, in the order they were created.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceBook {
    devices: Vec<Device>,
}

/// Turn a name into a slug: lowercase ASCII letters and digits joined by single
/// hyphens, at most `SLUG_MAX_LEN` characters. Characters outside ASCII are
/// dropped, so a purely Chinese name falls back to `"device"`.
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            // Any run of other characters becomes one hyphen.
            slug.push('-');
        }
    }
    slug.truncate(SLUG_MAX_LEN);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "device".to_owned()
    } else {
        slug.to_owned()
    }
}

/// `base`, or `base-2`, `base-3`, ... the first that `taken` does not hold.
/// The suffix is counted inside the length limit, so the result is still a slug.
pub(crate) fn unique_slug(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    let mut n: u32 = 2;
    loop {
        let suffix = format!("-{n}");
        let keep = SLUG_MAX_LEN - suffix.len();
        let stem = base
            .get(..keep.min(base.len()))
            .unwrap_or(base)
            .trim_end_matches('-');
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

/// Trim the name, check it, and clean the optional fields.
fn clean(input: DeviceInput) -> Result<DeviceInput, StoreError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() {
        return Err(StoreError::InvalidInput("name is required".into()));
    }
    if name.chars().count() > NAME_MAX_CHARS {
        return Err(StoreError::InvalidInput(format!(
            "name is longer than {NAME_MAX_CHARS} characters"
        )));
    }
    let optional = |v: Option<String>| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let mut tags: Vec<TagId> = Vec::new();
    for tag in input.tags {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    Ok(DeviceInput {
        name,
        model_no: optional(input.model_no),
        software_version: optional(input.software_version),
        tags,
    })
}

impl DeviceBook {
    pub fn load(home: &Path) -> Result<Self, StoreError> {
        let file: Option<DevicesFile> =
            read_json(&home.join(DEVICES_FILE), DEVICES_FILE, DEVICES_SCHEMA)?;
        let devices = file.map(|f| f.devices).unwrap_or_default();
        // Two devices with one id would make a session or credential point at
        // either. Refuse the file rather than pick one.
        let mut seen = std::collections::HashSet::new();
        for d in &devices {
            if !seen.insert(d.id.as_str()) {
                return Err(StoreError::InvalidDocument {
                    file: DEVICES_FILE.to_owned(),
                    why: format!("device id {:?} appears more than once", d.id.as_str()),
                });
            }
        }
        Ok(Self { devices })
    }

    pub fn save(&self, home: &Path) -> Result<(), StoreError> {
        let file = DevicesFile {
            schema_version: DEVICES_SCHEMA,
            devices: self.devices.clone(),
        };
        write_json(&home.join(DEVICES_FILE), &file)
    }

    pub fn list(&self) -> &[Device] {
        &self.devices
    }

    pub fn get(&self, id: &DeviceId) -> Option<&Device> {
        self.devices.iter().find(|d| &d.id == id)
    }

    /// Add a device. The `id` comes from the name and gets a numeric suffix if
    /// another device already has it.
    pub fn create(&mut self, input: DeviceInput) -> Result<&Device, StoreError> {
        let input = clean(input)?;
        let id = unique_slug(&slugify(&input.name), |s| {
            // A reserved word counts as taken, so a device named "Endpoint"
            // becomes `endpoint-2` instead of failing.
            is_reserved_id_word(s) || self.devices.iter().any(|d| d.id.as_str() == s)
        });
        let id = DeviceId::new(&id).map_err(|e| StoreError::InvalidInput(e.to_string()))?;
        self.devices.push(Device {
            id,
            name: input.name,
            model_no: input.model_no,
            software_version: input.software_version,
            tags: input.tags,
        });
        self.devices
            .last()
            .ok_or_else(|| StoreError::NotFound("the device that was just added".into()))
    }

    /// Change a device's fields. The `id` stays as it was, also when the name changes.
    pub fn update(&mut self, id: &DeviceId, input: DeviceInput) -> Result<&Device, StoreError> {
        // Validate first, so a refused update leaves the device untouched.
        let input = clean(input)?;
        let device = self
            .devices
            .iter_mut()
            .find(|d| &d.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("device {id}")))?;
        device.name = input.name;
        device.model_no = input.model_no;
        device.software_version = input.software_version;
        device.tags = input.tags;
        Ok(device)
    }

    pub fn delete(&mut self, id: &DeviceId) -> Result<Device, StoreError> {
        let at = self
            .devices
            .iter()
            .position(|d| &d.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("device {id}")))?;
        Ok(self.devices.remove(at))
    }

    /// Model numbers used before, most recent first, without repeats. For the
    /// suggestions under the model field.
    pub fn model_suggestions(&self) -> Vec<String> {
        recent_distinct(self.devices.iter().filter_map(|d| d.model_no.as_deref()))
    }

    pub fn software_version_suggestions(&self) -> Vec<String> {
        recent_distinct(
            self.devices
                .iter()
                .filter_map(|d| d.software_version.as_deref()),
        )
    }

    /// Remove `tag` from every device. Returns how many devices changed.
    pub fn remove_tag_everywhere(&mut self, tag: &TagId) -> usize {
        let mut changed = 0;
        for d in &mut self.devices {
            let before = d.tags.len();
            d.tags.retain(|t| t != tag);
            if d.tags.len() != before {
                changed += 1;
            }
        }
        changed
    }

    /// How many devices carry `tag`.
    pub fn tag_use_count(&self, tag: &TagId) -> usize {
        self.devices.iter().filter(|d| d.tags.contains(tag)).count()
    }
}

/// Values in creation order, newest first, each once.
fn recent_distinct<'a>(values: impl DoubleEndedIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values.rev() {
        if !out.iter().any(|seen| seen == v) {
            out.push(v.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serux_types::ids::validate_slug;

    fn name_only(name: &str) -> DeviceInput {
        DeviceInput {
            name: name.into(),
            ..DeviceInput::default()
        }
    }

    fn full(name: &str, model: &str, version: &str, tags: &[&str]) -> DeviceInput {
        DeviceInput {
            name: name.into(),
            model_no: Some(model.into()),
            software_version: Some(version.into()),
            tags: tags.iter().map(|t| TagId::new(t).unwrap()).collect(),
        }
    }

    #[test]
    fn slugify_keeps_lowercase_letters_and_digits_and_joins_with_hyphens() {
        assert_eq!(slugify("Thor A"), "thor-a");
        assert_eq!(slugify("N60-A1D1"), "n60-a1d1");
        assert_eq!(slugify("  many   spaces  "), "many-spaces");
        assert_eq!(slugify("a__b..c"), "a-b-c");
    }

    #[test]
    fn slugify_drops_non_ascii_and_falls_back_when_nothing_is_left() {
        assert_eq!(slugify("帕西尼 N60"), "n60");
        assert_eq!(slugify("设备"), "device");
        assert_eq!(slugify(""), "device");
        assert_eq!(slugify("---"), "device");
    }

    #[test]
    fn slugify_never_exceeds_the_slug_limit_or_ends_in_a_hyphen() {
        let s = slugify(&"ab ".repeat(40));

        assert!(s.len() <= SLUG_MAX_LEN, "{s}");
        assert!(!s.ends_with('-') && !s.starts_with('-'), "{s}");
        assert!(validate_slug(&s).is_ok());
    }

    #[test]
    fn a_name_alone_is_enough_to_save_a_device() {
        // AC-60.
        let mut book = DeviceBook::default();
        let d = book.create(name_only("Thor A")).unwrap().clone();

        assert_eq!(d.name, "Thor A");
        assert_eq!(d.id.as_str(), "thor-a");
        assert_eq!(d.model_no, None);
        assert_eq!(d.software_version, None);
        assert!(d.tags.is_empty());
    }

    #[test]
    fn a_device_named_endpoint_gets_a_numbered_id_because_the_word_is_reserved() {
        // `cred://endpoint/...` is the model endpoint key namespace (DESIGN.md 4.12).
        let mut book = DeviceBook::default();
        let first = book.create(name_only("Endpoint")).unwrap().clone();
        let second = book.create(name_only("ENDPOINT")).unwrap().clone();

        assert_eq!(first.name, "Endpoint");
        assert_eq!(first.id.as_str(), "endpoint-2");
        assert_eq!(second.id.as_str(), "endpoint-3");
    }

    #[test]
    fn a_blank_name_is_refused_and_names_the_field() {
        let mut book = DeviceBook::default();
        for bad in ["", "   ", "\t\n"] {
            match book.create(name_only(bad)) {
                Err(StoreError::InvalidInput(why)) => assert!(why.contains("name"), "{why}"),
                other => panic!("expected InvalidInput for {bad:?}, got {other:?}"),
            }
        }
        assert!(book.list().is_empty());
    }

    #[test]
    fn an_overlong_name_is_refused() {
        let mut book = DeviceBook::default();

        assert!(matches!(
            book.create(name_only(&"x".repeat(NAME_MAX_CHARS + 1))),
            Err(StoreError::InvalidInput(_))
        ));
        assert!(book.create(name_only(&"x".repeat(NAME_MAX_CHARS))).is_ok());
    }

    #[test]
    fn surrounding_whitespace_is_trimmed_and_empty_options_become_none() {
        let mut book = DeviceBook::default();
        let d = book
            .create(DeviceInput {
                name: "  Thor A  ".into(),
                model_no: Some("   ".into()),
                software_version: Some(String::new()),
                tags: vec![],
            })
            .unwrap();

        assert_eq!(d.name, "Thor A");
        assert_eq!(d.model_no, None);
        assert_eq!(d.software_version, None);
    }

    #[test]
    fn two_devices_with_the_same_name_get_different_ids() {
        let mut book = DeviceBook::default();
        let a = book.create(name_only("Thor A")).unwrap().id.clone();
        let b = book.create(name_only("Thor A")).unwrap().id.clone();
        let c = book.create(name_only("thor a")).unwrap().id.clone();

        assert_eq!(a.as_str(), "thor-a");
        assert_eq!(b.as_str(), "thor-a-2");
        assert_eq!(c.as_str(), "thor-a-3");
    }

    #[test]
    fn a_suffixed_id_still_fits_the_slug_limit() {
        let mut book = DeviceBook::default();
        let long = "x".repeat(40);
        book.create(name_only(&long)).unwrap();
        let second = book.create(name_only(&long)).unwrap();

        assert!(second.id.as_str().len() <= SLUG_MAX_LEN, "{}", second.id);
        assert_ne!(second.id.as_str(), slugify(&long));
    }

    #[test]
    fn renaming_a_device_keeps_its_id() {
        let mut book = DeviceBook::default();
        let id = book.create(name_only("Thor A")).unwrap().id.clone();

        let renamed = book.update(&id, name_only("Orin B")).unwrap();

        assert_eq!(renamed.name, "Orin B");
        assert_eq!(renamed.id, id);
        assert_eq!(book.list().len(), 1);
    }

    #[test]
    fn a_new_device_cannot_take_an_id_that_a_renamed_one_still_holds() {
        let mut book = DeviceBook::default();
        let id = book.create(name_only("Thor A")).unwrap().id.clone();
        book.update(&id, name_only("Orin B")).unwrap();

        let fresh = book.create(name_only("Thor A")).unwrap();

        assert_eq!(fresh.id.as_str(), "thor-a-2");
    }

    #[test]
    fn update_and_delete_report_an_unknown_id() {
        let mut book = DeviceBook::default();
        let ghost = DeviceId::new("ghost").unwrap();

        assert!(matches!(
            book.update(&ghost, name_only("x")),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(book.delete(&ghost), Err(StoreError::NotFound(_))));
    }

    #[test]
    fn a_refused_update_changes_nothing() {
        let mut book = DeviceBook::default();
        let id = book
            .create(full("Thor A", "N60", "JP7", &[]))
            .unwrap()
            .id
            .clone();

        assert!(book.update(&id, name_only("  ")).is_err());

        assert_eq!(book.get(&id).unwrap().model_no.as_deref(), Some("N60"));
    }

    #[test]
    fn delete_removes_and_returns_the_device() {
        let mut book = DeviceBook::default();
        let id = book.create(name_only("Thor A")).unwrap().id.clone();

        assert_eq!(book.delete(&id).unwrap().name, "Thor A");
        assert!(book.get(&id).is_none());
    }

    #[test]
    fn suggestions_list_earlier_values_newest_first_without_repeats() {
        let mut book = DeviceBook::default();
        book.create(full("a", "N60", "JetPack 7.1", &[])).unwrap();
        book.create(full("b", "N1100", "JetPack 7.1", &[])).unwrap();
        book.create(full("c", "N60", "JetPack 7.2", &[])).unwrap();
        book.create(name_only("d")).unwrap();

        assert_eq!(book.model_suggestions(), ["N60", "N1100"]);
        assert_eq!(
            book.software_version_suggestions(),
            ["JetPack 7.2", "JetPack 7.1"]
        );
    }

    #[test]
    fn tag_usage_is_counted_and_removable_everywhere() {
        let mut book = DeviceBook::default();
        book.create(full("a", "x", "y", &["acme", "globex"]))
            .unwrap();
        book.create(full("b", "x", "y", &["acme"])).unwrap();
        book.create(name_only("c")).unwrap();
        let acme = TagId::new("acme").unwrap();

        assert_eq!(book.tag_use_count(&acme), 2);
        assert_eq!(book.remove_tag_everywhere(&acme), 2);
        assert_eq!(book.tag_use_count(&acme), 0);
        assert_eq!(book.list()[0].tags, vec![TagId::new("globex").unwrap()]);
    }

    #[test]
    fn duplicate_tags_on_one_device_are_collapsed() {
        let mut book = DeviceBook::default();
        let d = book
            .create(full("a", "x", "y", &["acme", "acme", "globex"]))
            .unwrap();

        assert_eq!(d.tags.len(), 2);
    }

    #[test]
    fn saved_devices_load_back_in_order() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(full("Thor A", "N60", "JP7", &["acme"]))
            .unwrap();
        book.create(name_only("设备 B")).unwrap();
        book.create(name_only("测试板")).unwrap();
        book.save(dir.path()).unwrap();

        let loaded = DeviceBook::load(dir.path()).unwrap();

        assert_eq!(loaded, book);
        // The ASCII part of a mixed name is kept. A purely Chinese name has none.
        assert_eq!(loaded.list()[1].id.as_str(), "b");
        assert_eq!(loaded.list()[2].id.as_str(), "device");
    }

    #[test]
    fn the_file_uses_snake_case_keys_and_a_schema_version() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(full("Thor A", "N60", "JP7", &[])).unwrap();
        book.save(dir.path()).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap())
                .unwrap();

        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["devices"][0]["model_no"], "N60");
        assert_eq!(json["devices"][0]["software_version"], "JP7");
        assert!(json["devices"][0].get("modelNo").is_none());
    }

    #[test]
    fn a_missing_file_loads_as_an_empty_book() {
        let dir = TempDir::new();

        assert!(DeviceBook::load(dir.path()).unwrap().list().is_empty());
    }

    #[test]
    fn unknown_fields_are_ignored_so_later_versions_still_load() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"added":1,"devices":[
                {"id":"thor-a","name":"Thor A","platform":"jetson-thor",
                 "permission_mode":"ask","model_endpoint":"cloud"}]}"#,
        )
        .unwrap();

        let book = DeviceBook::load(dir.path()).unwrap();

        assert_eq!(book.list()[0].name, "Thor A");
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":2,"devices":[]}"#,
        )
        .unwrap();

        assert!(matches!(
            DeviceBook::load(dir.path()),
            Err(StoreError::UnsupportedSchema { found: 2, .. })
        ));
    }

    #[test]
    fn a_file_with_a_duplicate_id_is_refused_instead_of_silently_merged() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[
                {"id":"a","name":"One"},{"id":"a","name":"Two"}]}"#,
        )
        .unwrap();

        assert!(matches!(
            DeviceBook::load(dir.path()),
            Err(StoreError::InvalidDocument { .. })
        ));
    }
}
