//! Device profiles in `<SERUX_HOME>/devices.json` (F-DEV-01, AC-60).
//!
//! Only the name is required. Model, software version and tags may be left
//! empty. The `id` is made from the name once, then never changes, because
//! session directories, connection IDs and credential references all point at
//! it. Permission mode is not stored. Since v0.2 a device also carries its AI
//! settings (DESIGN.md F-DEV-07): the chosen endpoint, the redaction categories
//! switched off and the custom words. Files written before v0.2 read as "no AI
//! settings". A `cloud_consent` key left by v0.2 builds before ADR-0048 is
//! ignored on read and not written again. Since v0.2.5 a device also keeps the
//! index of its saved SSH passwords, `ssh_passwords` (ADR-0050): targets only,
//! the passwords are in the system credential store.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{is_reserved_id_word, DeviceId, EndpointId, SearchId, TagId, SLUG_MAX_LEN};
use serux_types::permission::Mode;

use crate::json_file::{read_json, write_json};
use crate::login_password::LoginTarget;
use crate::rules::StoredRule;
use crate::ssh_password::SshTarget;
use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const DEVICES_FILE: &str = "devices.json";
/// Format version written today.
pub const DEVICES_SCHEMA: u32 = 1;
/// Longest accepted name, in characters.
pub const NAME_MAX_CHARS: usize = 80;

/// Built-in redaction categories by the name stored in `redaction_off`, with
/// whether the FAE may switch them off (DESIGN.md 4.11). The names match
/// `serux_agent::redact::Category::label`; a test in `serux-app` keeps the two in step.
pub const REDACTION_CATEGORIES: [(&str, bool); 6] = [
    ("credential", false),
    ("private_key", false),
    ("auth_header", true),
    ("url_password", true),
    ("sensitive_key", true),
    ("known_token", true),
];
/// Longest custom word, in characters.
pub const TERM_MAX_CHARS: usize = 100;
/// Most custom words on one device or tag.
pub const TERMS_MAX: usize = 200;

/// The user's first-use confirmation for one search service on this device
/// (DESIGN.md 4.9.14). Read by `WebGate` to decide whether to ask again; older
/// builds ignore the key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebConsent {
    pub provider_id: SearchId,
    /// RFC 3339 time of the confirmation, shown in the audit trail.
    pub at: String,
}

/// What the user types in the form. Everything but `name` is optional.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceInput {
    pub name: String,
    pub model_no: Option<String>,
    pub hardware_version: Option<String>,
    pub software_version: Option<String>,
    pub tags: Vec<TagId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: DeviceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_no: Option<String>,
    /// Board revision such as `A1.0`. Added in v0.3.1 (T190); a file written
    /// before it reads as not set, and an older build ignores the key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardware_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_version: Option<String>,
    #[serde(default)]
    pub tags: Vec<TagId>,
    /// Model endpoint for this device. Empty means the global default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<EndpointId>,
    /// Redaction categories switched off for this device (by name).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redaction_off: Vec<String>,
    /// Words that must not leave this computer, on top of the customer tags' words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_terms: Vec<String>,
    /// Search services this device's user has confirmed, one record each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub web_consent: Vec<WebConsent>,
    /// The `user@host:port` targets whose SSH password was saved, in their
    /// normal form (ADR-0050). No password is here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ssh_passwords: Vec<SshTarget>,
    /// The users whose serial login password was saved (ADR-0051). No password is
    /// here. Written only when there are some; an older reader ignores it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub login_passwords: Vec<LoginTarget>,
    /// Rules this device keeps, from "do not ask again for this device" (DESIGN.md
    /// 4.8.3). Written only when there are some. A rule that is out of range is
    /// left out when the file is read.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "lenient_rules"
    )]
    pub rules: Vec<StoredRule>,
    /// The mode a connection to this device starts in, when it is not `ask`. Only
    /// `observe` is stored: `ask` is what absence means and `auto` is never a
    /// default (DESIGN.md 4.8.1).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_mode"
    )]
    pub default_mode: Option<Mode>,
}

/// Read the rules of a device one by one: a rule that does not parse or is out of
/// range is dropped, so one bad rule does not make the whole device book unreadable.
fn lenient_rules<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<StoredRule>, D::Error> {
    let raw: Vec<serde_json::Value> = Vec::deserialize(d)?;
    let mut seen = std::collections::HashSet::new();
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value::<StoredRule>(v).ok())
        .filter(|r| r.check().is_ok() && seen.insert(r.id.clone()))
        .collect())
}

/// `default_mode` as the file says it, or nothing: `auto` and anything unknown read
/// as the default `ask`, never as a refusal to open the file.
fn lenient_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Mode>, D::Error> {
    let raw: Option<serde_json::Value> = Option::deserialize(d)?;
    Ok(raw
        .and_then(|v| serde_json::from_value::<Mode>(v).ok())
        .filter(|m| m.can_be_default() && *m != Mode::Ask))
}

/// The AI settings the device window edits. Replaces the stored values as a whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiSettings {
    pub endpoint: Option<EndpointId>,
    pub redaction_off: Vec<String>,
    pub custom_terms: Vec<String>,
}

impl Device {
    /// `redaction_off` without names that are unknown or cannot be switched
    /// off, so a hand-edited file cannot weaken the always-on categories.
    pub fn effective_redaction_off(&self) -> Vec<String> {
        self.redaction_off
            .iter()
            .filter(|n| REDACTION_CATEGORIES.iter().any(|(c, off)| c == n && *off))
            .cloned()
            .collect()
    }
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
        hardware_version: optional(input.hardware_version),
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
            hardware_version: input.hardware_version,
            software_version: input.software_version,
            tags: input.tags,
            endpoint: None,
            redaction_off: Vec::new(),
            custom_terms: Vec::new(),
            web_consent: Vec::new(),
            ssh_passwords: Vec::new(),
            login_passwords: Vec::new(),
            rules: Vec::new(),
            default_mode: None,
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
        device.hardware_version = input.hardware_version;
        device.software_version = input.software_version;
        device.tags = input.tags;
        Ok(device)
    }

    /// Replace the device's AI settings. Refuses a category that is unknown or
    /// cannot be switched off, and bad custom words; the device is untouched then.
    pub fn set_ai_settings(
        &mut self,
        id: &DeviceId,
        settings: AiSettings,
    ) -> Result<&Device, StoreError> {
        let redaction_off = clean_redaction_off(settings.redaction_off)?;
        let custom_terms = clean_terms(settings.custom_terms)?;
        let device = self.find_mut(id)?;
        device.endpoint = settings.endpoint;
        device.redaction_off = redaction_off;
        device.custom_terms = custom_terms;
        Ok(device)
    }

    /// Record that the user confirmed `provider` on this device. A second
    /// confirmation replaces the first, so there is one record per service.
    pub fn record_web_consent(
        &mut self,
        id: &DeviceId,
        provider: &SearchId,
        at: &str,
    ) -> Result<(), StoreError> {
        let device = self.find_mut(id)?;
        device.web_consent.retain(|c| &c.provider_id != provider);
        device.web_consent.push(WebConsent {
            provider_id: provider.clone(),
            at: at.to_owned(),
        });
        Ok(())
    }

    /// Drop every device's record for `provider`, for when the service is
    /// deleted. Returns how many devices changed.
    pub fn clear_web_consent_everywhere(&mut self, provider: &SearchId) -> usize {
        let mut changed = 0;
        for d in &mut self.devices {
            let before = d.web_consent.len();
            d.web_consent.retain(|c| &c.provider_id != provider);
            if d.web_consent.len() != before {
                changed += 1;
            }
        }
        changed
    }

    /// Note that the password for `target` was saved on this device. Returns
    /// false when it was already noted, so it is never listed twice.
    pub fn add_ssh_password(
        &mut self,
        id: &DeviceId,
        target: &SshTarget,
    ) -> Result<bool, StoreError> {
        let target = target.normalized();
        let device = self.find_mut(id)?;
        if device.ssh_passwords.contains(&target) {
            return Ok(false);
        }
        device.ssh_passwords.push(target);
        Ok(true)
    }

    /// Forget that the password for `target` was saved. Returns false when it
    /// was not noted.
    pub fn remove_ssh_password(
        &mut self,
        id: &DeviceId,
        target: &SshTarget,
    ) -> Result<bool, StoreError> {
        let target = target.normalized();
        let device = self.find_mut(id)?;
        let before = device.ssh_passwords.len();
        device.ssh_passwords.retain(|t| t != &target);
        Ok(device.ssh_passwords.len() != before)
    }

    /// Whether the password for `target` was saved on this device. An unknown
    /// device has none.
    pub fn has_ssh_password(&self, id: &DeviceId, target: &SshTarget) -> bool {
        let target = target.normalized();
        self.get(id)
            .is_some_and(|d| d.ssh_passwords.contains(&target))
    }

    /// Note that the serial login password of `target` was saved on this device.
    /// Returns false when it was already noted, so it is never listed twice.
    pub fn add_login_password(
        &mut self,
        id: &DeviceId,
        target: &LoginTarget,
    ) -> Result<bool, StoreError> {
        let device = self.find_mut(id)?;
        if device.login_passwords.contains(target) {
            return Ok(false);
        }
        device.login_passwords.push(target.clone());
        Ok(true)
    }

    /// Forget that the serial login password of `target` was saved. Returns false
    /// when it was not noted.
    pub fn remove_login_password(
        &mut self,
        id: &DeviceId,
        target: &LoginTarget,
    ) -> Result<bool, StoreError> {
        let device = self.find_mut(id)?;
        let before = device.login_passwords.len();
        device.login_passwords.retain(|t| t != target);
        Ok(device.login_passwords.len() != before)
    }

    /// Whether the serial login password of `target` was saved on this device. An
    /// unknown device has none.
    pub fn has_login_password(&self, id: &DeviceId, target: &LoginTarget) -> bool {
        self.get(id)
            .is_some_and(|d| d.login_passwords.contains(target))
    }

    /// Every saved target of every device, with its device, in device order.
    pub fn all_ssh_passwords(&self) -> Vec<(DeviceId, SshTarget)> {
        self.devices
            .iter()
            .flat_map(|d| d.ssh_passwords.iter().map(|t| (d.id.clone(), t.clone())))
            .collect()
    }

    /// Keep a rule on this device (DESIGN.md 4.8.3). A second rule with the same id
    /// replaces the first, so asking to stop asking twice leaves one rule.
    pub fn add_rule(&mut self, id: &DeviceId, rule: StoredRule) -> Result<(), StoreError> {
        rule.check().map_err(StoreError::InvalidInput)?;
        let device = self.find_mut(id)?;
        device.rules.retain(|r| r.id != rule.id);
        device.rules.push(rule);
        Ok(())
    }

    /// Drop a rule of this device by its id. `Ok(false)` when it has no such rule.
    pub fn remove_rule(&mut self, id: &DeviceId, rule_id: &str) -> Result<bool, StoreError> {
        let device = self.find_mut(id)?;
        let before = device.rules.len();
        device.rules.retain(|r| r.id != rule_id);
        Ok(device.rules.len() != before)
    }

    /// Set the mode this device starts in. `None` and `Ask` both mean the default and
    /// store nothing. `Auto` is refused: it lasts one session and is never a default.
    pub fn set_default_mode(
        &mut self,
        id: &DeviceId,
        mode: Option<Mode>,
    ) -> Result<(), StoreError> {
        if mode.is_some_and(|m| !m.can_be_default()) {
            return Err(StoreError::InvalidInput(
                "auto cannot be the default mode of a device".to_owned(),
            ));
        }
        let device = self.find_mut(id)?;
        device.default_mode = mode.filter(|m| *m != Mode::Ask);
        Ok(())
    }

    fn find_mut(&mut self, id: &DeviceId) -> Result<&mut Device, StoreError> {
        self.devices
            .iter_mut()
            .find(|d| &d.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("device {id}")))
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

    pub fn hardware_version_suggestions(&self) -> Vec<String> {
        recent_distinct(
            self.devices
                .iter()
                .filter_map(|d| d.hardware_version.as_deref()),
        )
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

fn clean_redaction_off(names: Vec<String>) -> Result<Vec<String>, StoreError> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        match REDACTION_CATEGORIES.iter().find(|(c, _)| *c == name) {
            None => {
                return Err(StoreError::InvalidInput(format!(
                    "unknown redaction category {name:?}"
                )))
            }
            Some((_, false)) => {
                return Err(StoreError::InvalidInput(format!(
                    "redaction category {name:?} cannot be switched off"
                )))
            }
            Some(_) if out.contains(&name) => {}
            Some(_) => out.push(name),
        }
    }
    Ok(out)
}

/// Trim custom words, drop empty ones and repeats, and check length and count.
/// Shared by devices and customer tags.
pub(crate) fn clean_terms(terms: Vec<String>) -> Result<Vec<String>, StoreError> {
    let mut out: Vec<String> = Vec::new();
    for term in terms {
        let term = term.trim().to_owned();
        if term.is_empty() || out.contains(&term) {
            continue;
        }
        if term.chars().count() > TERM_MAX_CHARS {
            return Err(StoreError::InvalidInput(format!(
                "a custom word is longer than {TERM_MAX_CHARS} characters"
            )));
        }
        if term.chars().any(char::is_control) {
            return Err(StoreError::InvalidInput(
                "a custom word has a control character".into(),
            ));
        }
        out.push(term);
    }
    if out.len() > TERMS_MAX {
        return Err(StoreError::InvalidInput(format!(
            "more than {TERMS_MAX} custom words"
        )));
    }
    Ok(out)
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
    use serux_types::permission::RuleDecision;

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
            ..DeviceInput::default()
        }
    }

    #[test]
    fn a_hardware_version_is_trimmed_stored_and_updated() {
        // T190: "A1.0", "A1.1" and so on, next to the model and software version.
        let mut book = DeviceBook::default();
        let id = book
            .create(DeviceInput {
                name: "Thor A".into(),
                hardware_version: Some("  A1.0 ".into()),
                ..DeviceInput::default()
            })
            .unwrap()
            .id
            .clone();
        assert_eq!(
            book.get(&id).unwrap().hardware_version.as_deref(),
            Some("A1.0")
        );

        book.update(
            &id,
            DeviceInput {
                name: "Thor A".into(),
                hardware_version: Some("A1.1".into()),
                ..DeviceInput::default()
            },
        )
        .unwrap();
        assert_eq!(
            book.get(&id).unwrap().hardware_version.as_deref(),
            Some("A1.1")
        );

        book.update(&id, name_only("Thor A")).unwrap();
        assert_eq!(book.get(&id).unwrap().hardware_version, None);
    }

    #[test]
    fn hardware_version_suggestions_list_used_values_once() {
        let mut book = DeviceBook::default();
        for (name, hw) in [("a", "A1.0"), ("b", "A1.1"), ("c", "A1.0")] {
            book.create(DeviceInput {
                name: name.into(),
                hardware_version: Some(hw.into()),
                ..DeviceInput::default()
            })
            .unwrap();
        }

        let mut got = book.hardware_version_suggestions();
        got.sort();
        assert_eq!(got, ["A1.0", "A1.1"]);
    }

    #[test]
    fn a_file_without_hardware_version_still_loads_and_none_is_not_written() {
        // The field is only added: older files read as "not set", and a device
        // without one writes no key, so an older build reads the file as before.
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.save(dir.path()).unwrap();

        let text = std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap();
        assert!(!text.contains("hardware_version"), "{text}");
        let again = DeviceBook::load(dir.path()).unwrap();
        assert_eq!(again.list()[0].hardware_version, None);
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
        assert_eq!(d.hardware_version, None);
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
                hardware_version: Some("  ".into()),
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

    // --- T54: AI settings (F-DEV-07) ---

    fn eid(s: &str) -> serux_types::ids::EndpointId {
        serux_types::ids::EndpointId::new(s).unwrap()
    }

    fn device_id(book: &DeviceBook) -> DeviceId {
        book.list()[0].id.clone()
    }

    #[test]
    fn a_v01_file_reads_with_empty_ai_settings() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[{"id":"thor-a","name":"Thor A"}]}"#,
        )
        .unwrap();

        let d = DeviceBook::load(dir.path()).unwrap().list()[0].clone();

        assert_eq!(d.endpoint, None);
        assert!(d.redaction_off.is_empty() && d.custom_terms.is_empty());
    }

    #[test]
    fn ai_settings_round_trip_through_the_file_with_documented_keys() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.set_ai_settings(
            &id,
            AiSettings {
                endpoint: Some(eid("vllm-lab")),
                redaction_off: vec!["auth_header".into()],
                custom_terms: vec!["Project Falcon".into()],
            },
        )
        .unwrap();
        book.save(dir.path()).unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap())
                .unwrap();
        let dev = &json["devices"][0];
        assert_eq!(dev["endpoint"], "vllm-lab");
        assert_eq!(dev["redaction_off"][0], "auth_header");
        assert_eq!(dev["custom_terms"][0], "Project Falcon");
        assert!(dev.get("cloud_consent").is_none());
        assert_eq!(DeviceBook::load(dir.path()).unwrap(), book);
    }

    #[test]
    fn a_device_without_ai_settings_writes_none_of_the_new_keys() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap();

        for key in ["endpoint", "cloud_consent", "redaction_off", "custom_terms"] {
            assert!(!text.contains(key), "{key} leaked into {text}");
        }
    }

    #[test]
    fn editing_the_form_fields_keeps_the_ai_settings() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.set_ai_settings(
            &id,
            AiSettings {
                custom_terms: vec!["falcon".into()],
                ..AiSettings::default()
            },
        )
        .unwrap();
        book.update(&id, name_only("Orin B")).unwrap();

        let d = book.get(&id).unwrap();
        assert_eq!(d.custom_terms, vec!["falcon".to_owned()]);
    }

    // ADR-0048: `cloud_consent` is no longer written. A file that still has it
    // (single table or list) reads as before, and saving drops the key.
    #[test]
    fn an_old_cloud_consent_key_reads_and_is_not_written_back() {
        for old in [
            r#"{"endpoint_id":"c1","at":"2026-11-21T09:30:00Z"}"#,
            r#"[{"endpoint_id":"c1","at":"2026-11-21T09:30:00Z"}]"#,
        ] {
            let dir = TempDir::new();
            let file = format!(
                r#"{{"schema_version":1,"devices":[{{"id":"a","name":"A","endpoint":"c1",
                  "custom_terms":["falcon"],"cloud_consent":{old}}}]}}"#
            );
            std::fs::write(dir.path().join(DEVICES_FILE), file).unwrap();

            let mut book = DeviceBook::load(dir.path()).unwrap();
            let id = DeviceId::new("a").unwrap();
            let d = book.get(&id).unwrap();
            assert_eq!(d.name, "A");
            assert_eq!(d.custom_terms, vec!["falcon".to_owned()]);

            book.set_ai_settings(
                &id,
                AiSettings {
                    endpoint: Some(eid("c2")),
                    ..AiSettings::default()
                },
            )
            .unwrap();
            book.save(dir.path()).unwrap();
            let text = std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap();
            assert!(!text.contains("cloud_consent"), "{text}");
            assert_eq!(DeviceBook::load(dir.path()).unwrap().list().len(), 1);
        }
    }

    #[test]
    fn categories_that_cannot_be_switched_off_are_refused() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);

        for bad in ["credential", "private_key", "no_such_category"] {
            let r = book.set_ai_settings(
                &id,
                AiSettings {
                    redaction_off: vec![bad.into()],
                    ..AiSettings::default()
                },
            );
            assert!(matches!(r, Err(StoreError::InvalidInput(_))), "{bad}");
        }
        assert!(book.get(&id).unwrap().redaction_off.is_empty());
    }

    #[test]
    fn a_file_that_lists_a_locked_category_as_off_does_not_turn_it_off() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[{"id":"a","name":"A",
              "redaction_off":["credential","auth_header","bogus"]}]}"#,
        )
        .unwrap();

        let d = DeviceBook::load(dir.path()).unwrap().list()[0].clone();

        assert_eq!(d.effective_redaction_off(), vec!["auth_header".to_owned()]);
    }

    #[test]
    fn custom_term_limits_are_the_documented_numbers() {
        // DESIGN.md §4.11 states 100 characters and 200 words.
        assert_eq!(TERM_MAX_CHARS, 100);
        assert_eq!(TERMS_MAX, 200);
        let ok = clean_terms(vec!["x".repeat(100)]).unwrap();
        assert_eq!(ok[0].chars().count(), 100);
        // Characters, not bytes: 100 multi-byte characters are allowed.
        assert!(clean_terms(vec!["字".repeat(100)]).is_ok());
        assert!(clean_terms(vec!["字".repeat(101)]).is_err());
        let words: Vec<String> = (0..200).map(|i| format!("w{i}")).collect();
        assert_eq!(clean_terms(words).unwrap().len(), 200);
        let words: Vec<String> = (0..201).map(|i| format!("w{i}")).collect();
        assert!(clean_terms(words).is_err());
        // Duplicates are dropped before counting.
        assert_eq!(clean_terms(vec!["a".into(); 300]).unwrap().len(), 1);
    }

    #[test]
    fn custom_terms_are_trimmed_deduplicated_and_bounded() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        let set = |book: &mut DeviceBook, terms: Vec<String>| {
            book.set_ai_settings(
                &id,
                AiSettings {
                    custom_terms: terms,
                    ..AiSettings::default()
                },
            )
            .map(|d| d.custom_terms.clone())
        };

        let ok = set(
            &mut book,
            vec!["  falcon ".into(), "falcon".into(), "  ".into()],
        );
        assert_eq!(ok.unwrap(), vec!["falcon".to_owned()]);
        let long = set(&mut book, vec!["x".repeat(TERM_MAX_CHARS + 1)]);
        assert!(matches!(long, Err(StoreError::InvalidInput(_))));
        let many = set(
            &mut book,
            (0..=TERMS_MAX).map(|i| format!("w{i}")).collect(),
        );
        assert!(matches!(many, Err(StoreError::InvalidInput(_))));
        let ctrl = set(&mut book, vec!["a\nb".into()]);
        assert!(matches!(ctrl, Err(StoreError::InvalidInput(_))));
    }

    #[test]
    fn ai_settings_of_an_unknown_device_are_not_found() {
        let mut book = DeviceBook::default();
        let ghost = DeviceId::new("ghost").unwrap();

        assert!(matches!(
            book.set_ai_settings(&ghost, AiSettings::default()),
            Err(StoreError::NotFound(_))
        ));
    }

    // --- T90: web_consent (DESIGN.md 4.9.14, 4.10.4) ---

    fn sid(s: &str) -> serux_types::ids::SearchId {
        serux_types::ids::SearchId::new(s).unwrap()
    }

    #[test]
    fn web_consent_is_one_record_per_service_and_a_second_grant_replaces_the_first() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.record_web_consent(&id, &sid("brave"), "2026-11-24T08:00:00Z")
            .unwrap();
        book.record_web_consent(&id, &sid("lab"), "2026-11-24T08:01:00Z")
            .unwrap();
        book.record_web_consent(&id, &sid("brave"), "2026-11-24T09:00:00Z")
            .unwrap();

        let records = &book.get(&id).unwrap().web_consent;
        assert_eq!(records.len(), 2);
        let brave = records
            .iter()
            .find(|r| r.provider_id == sid("brave"))
            .unwrap();
        assert_eq!(brave.at, "2026-11-24T09:00:00Z");
    }

    #[test]
    fn web_consent_round_trips_with_documented_keys_and_is_absent_when_empty() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.create(name_only("Thor B")).unwrap();
        let id = device_id(&book);
        book.record_web_consent(&id, &sid("brave"), "2026-11-24T08:00:00Z")
            .unwrap();
        book.save(dir.path()).unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap())
                .unwrap();
        assert_eq!(json["devices"][0]["web_consent"][0]["provider_id"], "brave");
        assert_eq!(
            json["devices"][0]["web_consent"][0]["at"],
            "2026-11-24T08:00:00Z"
        );
        assert!(json["devices"][1].get("web_consent").is_none());
        assert_eq!(DeviceBook::load(dir.path()).unwrap(), book);
    }

    #[test]
    fn a_file_without_web_consent_reads_as_no_consent() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[{"id":"thor-a","name":"Thor A"}]}"#,
        )
        .unwrap();
        let d = DeviceBook::load(dir.path()).unwrap().list()[0].clone();
        assert!(d.web_consent.is_empty());
    }

    #[test]
    fn form_edits_and_ai_settings_keep_web_consent() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.record_web_consent(&id, &sid("brave"), "2026-11-24T08:00:00Z")
            .unwrap();
        book.update(&id, name_only("Thor A2")).unwrap();
        book.set_ai_settings(&id, AiSettings::default()).unwrap();
        assert_eq!(book.get(&id).unwrap().web_consent.len(), 1);
    }

    #[test]
    fn removing_a_service_clears_its_records_on_every_device_and_only_its_own() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.create(name_only("Thor B")).unwrap();
        book.create(name_only("Thor C")).unwrap();
        let ids: Vec<DeviceId> = book.list().iter().map(|d| d.id.clone()).collect();
        for id in &ids[..2] {
            book.record_web_consent(id, &sid("brave"), "2026-11-24T08:00:00Z")
                .unwrap();
        }
        book.record_web_consent(&ids[0], &sid("lab"), "2026-11-24T08:00:00Z")
            .unwrap();

        assert_eq!(book.clear_web_consent_everywhere(&sid("brave")), 2);

        assert_eq!(book.get(&ids[0]).unwrap().web_consent.len(), 1);
        assert!(book.get(&ids[1]).unwrap().web_consent.is_empty());
        assert_eq!(book.clear_web_consent_everywhere(&sid("brave")), 0);
    }

    #[test]
    fn web_consent_of_an_unknown_device_is_not_found() {
        let mut book = DeviceBook::default();
        let missing = DeviceId::new("nope").unwrap();
        assert!(matches!(
            book.record_web_consent(&missing, &sid("brave"), "2026-11-24T08:00:00Z"),
            Err(StoreError::NotFound(_))
        ));
    }

    // ADR-0051: the index of saved serial login passwords. Users only, never a password.

    fn login(user: &str) -> crate::login_password::LoginTarget {
        crate::login_password::LoginTarget::new(user)
    }

    #[test]
    fn login_password_a_saved_user_is_added_once_and_found_by_the_exact_name() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);

        assert!(book.add_login_password(&id, &login("root")).unwrap());
        assert!(!book.add_login_password(&id, &login("root")).unwrap());

        assert_eq!(book.get(&id).unwrap().login_passwords, [login("root")]);
        assert!(book.has_login_password(&id, &login("root")));
        assert!(
            !book.has_login_password(&id, &login("Root")),
            "case sensitive"
        );
    }

    #[test]
    fn login_password_removing_takes_out_only_that_user() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.add_login_password(&id, &login("root")).unwrap();
        book.add_login_password(&id, &login("admin")).unwrap();

        assert!(book.remove_login_password(&id, &login("root")).unwrap());
        assert!(!book.remove_login_password(&id, &login("root")).unwrap());

        assert_eq!(book.get(&id).unwrap().login_passwords, [login("admin")]);
    }

    #[test]
    fn login_password_an_unknown_device_is_not_found() {
        let mut book = DeviceBook::default();
        let missing = DeviceId::new("nobody").unwrap();
        assert!(matches!(
            book.add_login_password(&missing, &login("root")),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            book.remove_login_password(&missing, &login("root")),
            Err(StoreError::NotFound(_))
        ));
        assert!(!book.has_login_password(&missing, &login("root")));
    }

    #[test]
    fn login_password_the_index_is_written_without_a_password_and_left_out_when_empty() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.create(name_only("Thor B")).unwrap();
        let id = device_id(&book);
        book.add_login_password(&id, &login("root")).unwrap();

        book.save(dir.path()).unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap())
                .unwrap();
        assert_eq!(json["schema_version"], 1, "the version does not change");
        assert_eq!(
            json["devices"][0]["login_passwords"],
            serde_json::json!([{ "user": "root" }])
        );
        assert!(json["devices"][1].get("login_passwords").is_none());
        assert_eq!(DeviceBook::load(dir.path()).unwrap(), book);
    }

    #[test]
    fn login_password_a_file_from_before_reads_as_none_saved() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[{"id":"thor-a","name":"Thor A"}]}"#,
        )
        .unwrap();
        assert!(DeviceBook::load(dir.path()).unwrap().list()[0]
            .login_passwords
            .is_empty());
    }

    #[test]
    fn login_password_form_edits_and_ai_settings_keep_the_index() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.add_login_password(&id, &login("root")).unwrap();

        book.update(&id, name_only("Thor A2")).unwrap();
        book.set_ai_settings(&id, AiSettings::default()).unwrap();

        assert_eq!(book.get(&id).unwrap().login_passwords.len(), 1);
    }

    // ADR-0050: the index of saved SSH passwords. It holds targets, never a password.

    fn target(user: &str, host: &str, port: u16) -> crate::ssh_password::SshTarget {
        crate::ssh_password::SshTarget::new(user, host, port)
    }

    #[test]
    fn ssh_password_a_saved_target_is_added_once_in_its_normal_form() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);

        assert!(book
            .add_ssh_password(&id, &target("root", " Thor.Lab. ", 22))
            .unwrap());
        assert!(
            !book
                .add_ssh_password(&id, &target("root", "thor.lab", 22))
                .unwrap(),
            "the same one"
        );

        assert_eq!(
            book.get(&id).unwrap().ssh_passwords,
            [target("root", "thor.lab", 22)]
        );
    }

    #[test]
    fn ssh_password_has_says_whether_a_target_is_saved_in_any_spelling_of_its_host() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.add_ssh_password(&id, &target("root", "thor.lab", 22))
            .unwrap();

        assert!(book.has_ssh_password(&id, &target("root", "THOR.LAB.", 22)));
        assert!(!book.has_ssh_password(&id, &target("Root", "thor.lab", 22)));
        assert!(!book.has_ssh_password(&id, &target("root", "thor.lab", 2222)));
    }

    #[test]
    fn ssh_password_removing_takes_out_only_that_target() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.add_ssh_password(&id, &target("root", "10.0.0.5", 22))
            .unwrap();
        book.add_ssh_password(&id, &target("admin", "10.0.0.5", 22))
            .unwrap();

        assert!(book
            .remove_ssh_password(&id, &target("root", "10.0.0.5", 22))
            .unwrap());
        assert!(
            !book
                .remove_ssh_password(&id, &target("root", "10.0.0.5", 22))
                .unwrap(),
            "already gone"
        );

        assert_eq!(
            book.get(&id).unwrap().ssh_passwords,
            [target("admin", "10.0.0.5", 22)]
        );
    }

    #[test]
    fn ssh_password_an_unknown_device_is_not_found() {
        let mut book = DeviceBook::default();
        let missing = DeviceId::new("nobody").unwrap();
        assert!(matches!(
            book.add_ssh_password(&missing, &target("root", "h", 22)),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            book.remove_ssh_password(&missing, &target("root", "h", 22)),
            Err(StoreError::NotFound(_))
        ));
        assert!(!book.has_ssh_password(&missing, &target("root", "h", 22)));
    }

    #[test]
    fn ssh_password_the_index_is_written_and_read_back_and_left_out_when_empty() {
        let dir = TempDir::new();
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.create(name_only("Thor B")).unwrap();
        let id = device_id(&book);
        book.add_ssh_password(&id, &target("root", "10.0.0.5", 22))
            .unwrap();

        book.save(dir.path()).unwrap();

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap())
                .unwrap();
        assert_eq!(json["schema_version"], 1, "the version does not change");
        assert_eq!(
            json["devices"][0]["ssh_passwords"],
            serde_json::json!([{ "user": "root", "host": "10.0.0.5", "port": 22 }])
        );
        assert!(json["devices"][1].get("ssh_passwords").is_none());
        assert_eq!(DeviceBook::load(dir.path()).unwrap(), book);
    }

    #[test]
    fn ssh_password_a_file_from_before_reads_as_none_saved() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(DEVICES_FILE),
            r#"{"schema_version":1,"devices":[{"id":"thor-a","name":"Thor A"}]}"#,
        )
        .unwrap();
        assert!(DeviceBook::load(dir.path()).unwrap().list()[0]
            .ssh_passwords
            .is_empty());
    }

    #[test]
    fn ssh_password_form_edits_and_ai_settings_keep_the_index() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        let id = device_id(&book);
        book.add_ssh_password(&id, &target("root", "10.0.0.5", 22))
            .unwrap();

        book.update(&id, name_only("Thor A2")).unwrap();
        book.set_ai_settings(&id, AiSettings::default()).unwrap();

        assert_eq!(book.get(&id).unwrap().ssh_passwords.len(), 1);
    }

    #[test]
    fn ssh_password_every_saved_target_of_every_device_is_listed_with_its_device() {
        let mut book = DeviceBook::default();
        book.create(name_only("Thor A")).unwrap();
        book.create(name_only("Thor B")).unwrap();
        let ids: Vec<DeviceId> = book.list().iter().map(|d| d.id.clone()).collect();
        book.add_ssh_password(&ids[0], &target("root", "10.0.0.5", 22))
            .unwrap();
        book.add_ssh_password(&ids[1], &target("admin", "10.0.0.6", 22))
            .unwrap();

        let all = book.all_ssh_passwords();

        assert_eq!(
            all,
            [
                (ids[0].clone(), target("root", "10.0.0.5", 22)),
                (ids[1].clone(), target("admin", "10.0.0.6", 22)),
            ]
        );
    }

    // --- rules and the default mode (T124, DESIGN.md 4.8.3, 4.13.3) --------------

    fn stored(id: &str, decision: RuleDecision, pattern: &str) -> StoredRule {
        StoredRule {
            id: id.to_owned(),
            decision,
            console: None,
            pattern: pattern.to_owned(),
            note: None,
        }
    }

    fn book_with_one() -> (DeviceBook, DeviceId) {
        let mut book = DeviceBook::default();
        let id = book.create(name_only("Thor")).unwrap().id.clone();
        (book, id)
    }

    fn device_json(extra: &str) -> String {
        format!(r#"{{"schema_version":1,"devices":[{{"id":"thor","name":"Thor"{extra}}}]}}"#)
    }

    fn load_text(text: &str) -> DeviceBook {
        let dir = TempDir::new();
        std::fs::write(dir.path().join(DEVICES_FILE), text).unwrap();
        DeviceBook::load(dir.path()).unwrap()
    }

    #[test]
    fn a_device_has_no_rules_and_no_default_mode_until_given() {
        let (book, id) = book_with_one();
        let device = book.get(&id).unwrap();
        assert!(device.rules.is_empty());
        assert_eq!(device.default_mode, None);
    }

    #[test]
    fn nothing_is_written_for_an_empty_set_of_rules_or_the_default_mode() {
        let dir = TempDir::new();
        let (book, _) = book_with_one();
        book.save(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap();
        assert!(!text.contains("\"rules\""), "{text}");
        assert!(!text.contains("default_mode"), "{text}");
    }

    #[test]
    fn rules_and_the_default_mode_are_written_and_read_back() {
        let dir = TempDir::new();
        let (mut book, id) = book_with_one();
        book.add_rule(&id, stored("dev-allow-ls", RuleDecision::Allow, "ls *"))
            .unwrap();
        book.set_default_mode(&id, Some(Mode::Observe)).unwrap();
        book.save(dir.path()).unwrap();

        let text = std::fs::read_to_string(dir.path().join(DEVICES_FILE)).unwrap();
        assert!(text.contains("\"default_mode\": \"observe\""), "{text}");
        assert!(text.contains("\"match\": \"ls *\""), "{text}");

        let back = DeviceBook::load(dir.path()).unwrap();
        let device = back.get(&id).unwrap();
        assert_eq!(device.default_mode, Some(Mode::Observe));
        assert_eq!(
            device.rules,
            vec![stored("dev-allow-ls", RuleDecision::Allow, "ls *")]
        );
    }

    #[test]
    fn a_file_from_before_these_fields_reads_without_them() {
        let book = load_text(&device_json(""));
        let device = &book.list()[0];
        assert!(device.rules.is_empty());
        assert_eq!(device.default_mode, None);
    }

    #[test]
    fn a_default_mode_that_is_not_observe_reads_as_the_default_and_does_not_fail_the_file() {
        for value in ["\"ask\"", "\"auto\"", "\"yolo\"", "7", "null", "[]"] {
            let book = load_text(&device_json(&format!(",\"default_mode\":{value}")));
            assert_eq!(book.list()[0].default_mode, None, "{value}");
        }
        let book = load_text(&device_json(",\"default_mode\":\"observe\""));
        assert_eq!(book.list()[0].default_mode, Some(Mode::Observe));
    }

    #[test]
    fn a_rule_that_is_out_of_range_is_left_out_and_the_others_are_kept() {
        let rules = r#","rules":[
            {"id":"ok","decision":"ask","match":"ls *"},
            {"id":"bad-decision","decision":"yolo","match":"ls"},
            {"id":"no-match","decision":"ask"},
            {"id":"star-in-the-middle","decision":"ask","match":"ls * x"},
            {"id":"ok","decision":"deny","match":"cat"},
            {"id":"fine-too","decision":"deny","match":"reboot"}]"#;
        let book = load_text(&device_json(rules));
        let ids: Vec<&str> = book.list()[0].rules.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["ok", "fine-too"]);
    }

    #[test]
    fn asking_not_to_ask_twice_keeps_one_rule() {
        let (mut book, id) = book_with_one();
        book.add_rule(&id, stored("a", RuleDecision::Allow, "ls *"))
            .unwrap();
        book.add_rule(&id, stored("a", RuleDecision::Allow, "ls *"))
            .unwrap();
        assert_eq!(book.get(&id).unwrap().rules.len(), 1);
    }

    #[test]
    fn a_rule_out_of_range_is_refused_and_the_device_is_untouched() {
        let (mut book, id) = book_with_one();
        for bad in [
            stored("", RuleDecision::Ask, "ls"),
            stored("a", RuleDecision::Ask, ""),
            stored("a", RuleDecision::Ask, "ls * x"),
        ] {
            assert!(matches!(
                book.add_rule(&id, bad),
                Err(StoreError::InvalidInput(_))
            ));
        }
        assert!(book.get(&id).unwrap().rules.is_empty());
    }

    #[test]
    fn a_rule_is_removed_by_id() {
        let (mut book, id) = book_with_one();
        book.add_rule(&id, stored("a", RuleDecision::Ask, "ls *"))
            .unwrap();
        assert!(book.remove_rule(&id, "a").unwrap());
        assert!(!book.remove_rule(&id, "a").unwrap());
        assert!(book.get(&id).unwrap().rules.is_empty());
    }

    #[test]
    fn rules_and_the_default_mode_of_an_unknown_device_are_refused() {
        let mut book = DeviceBook::default();
        let ghost = DeviceId::new("ghost").unwrap();
        assert!(matches!(
            book.add_rule(&ghost, stored("a", RuleDecision::Ask, "ls")),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            book.remove_rule(&ghost, "a"),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            book.set_default_mode(&ghost, Some(Mode::Observe)),
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn auto_cannot_be_the_default_and_ask_stores_nothing() {
        let (mut book, id) = book_with_one();
        assert!(matches!(
            book.set_default_mode(&id, Some(Mode::Auto)),
            Err(StoreError::InvalidInput(_))
        ));
        book.set_default_mode(&id, Some(Mode::Observe)).unwrap();
        book.set_default_mode(&id, Some(Mode::Ask)).unwrap();
        assert_eq!(book.get(&id).unwrap().default_mode, None);
        book.set_default_mode(&id, Some(Mode::Observe)).unwrap();
        book.set_default_mode(&id, None).unwrap();
        assert_eq!(book.get(&id).unwrap().default_mode, None);
    }
}
