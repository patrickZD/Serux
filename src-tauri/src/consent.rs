//! First-send consent for `cloud` endpoints and per-device redaction changes
//! (T54, DESIGN.md 4.11, F-LLM-04, F-DEV-07, RL-08, RL-10).
//!
//! The conversation (T56) calls `Consent::check` before it sends a turn. Only
//! `Gate::Proceed` allows bytes to leave; `Gate::Need` carries the `NeedConsent`
//! payload for the window, and the turn waits for `Consent::answer`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use serux_store::device::AiSettings;
use serux_store::endpoints::{Endpoint, Location};
use serux_types::event::{Actor, EventType};
use serux_types::ids::EndpointId;
use time::OffsetDateTime;

use crate::catalog::{Catalog, CatalogError, CatalogState};

/// Above this many bytes the preview shows only the head and the tail (DESIGN.md 4.11).
pub const PREVIEW_LIMIT: usize = 4096;

/// The redacted content of the turn that is about to leave, for the dialog.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub text: String,
    /// Size of the whole redacted content, not of `text`.
    pub bytes: usize,
    pub truncated: bool,
}

/// The `NeedConsent` payload (DESIGN.md 4.9.9) with the preview attached.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NeedConsent {
    pub device_id: String,
    pub endpoint_id: String,
    pub endpoint_name: String,
    pub preview: Preview,
}

/// Whether the turn may go out.
#[derive(Debug, PartialEq, Eq)]
pub enum Gate {
    Proceed,
    Need(NeedConsent),
}

/// The customer's answer. `Declined` means nothing is sent this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Send,
    Declined,
}

/// One audit event to append to a device's open session.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub ts: OffsetDateTime,
    pub event_type: EventType,
    pub actor: Actor,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditError {
    /// The device has no open session, so there is no audit log to write to.
    NoSession,
    Failed,
}

/// Where audit events go. `DeviceSessions` implements it.
pub trait AuditSink {
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError>;
}

#[derive(Debug)]
pub enum ConsentError {
    /// The audit record could not be written, so nothing may be sent (RL-10).
    Audit,
    Catalog(CatalogError),
}

impl fmt::Display for ConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConsentError::Audit => write!(f, "the audit record could not be written"),
            ConsentError::Catalog(e) => write!(f, "{}", e.message),
        }
    }
}

impl From<CatalogError> for ConsentError {
    fn from(e: CatalogError) -> Self {
        ConsentError::Catalog(e)
    }
}

impl From<ConsentError> for CatalogError {
    fn from(e: ConsentError) -> Self {
        match e {
            ConsentError::Catalog(c) => c,
            ConsentError::Audit => CatalogError::new(e.to_string()),
        }
    }
}

/// Cut `text` to head and tail when it is longer than `PREVIEW_LIMIT`.
pub fn preview_of(text: &str) -> Preview {
    let bytes = text.len();
    if bytes <= PREVIEW_LIMIT {
        return Preview {
            text: text.to_owned(),
            bytes,
            truncated: false,
        };
    }
    let half = PREVIEW_LIMIT / 2;
    let mut head_end = half;
    while !text.is_char_boundary(head_end) {
        head_end -= 1;
    }
    let mut tail_start = bytes - half;
    while !text.is_char_boundary(tail_start) {
        tail_start += 1;
    }
    Preview {
        text: format!(
            "{}
...
{}",
            &text[..head_end],
            &text[tail_start..]
        ),
        bytes,
        truncated: true,
    }
}

/// Events waiting for a session to be written into, per device.
#[derive(Default)]
pub struct Consent {
    pending: Mutex<HashMap<String, Vec<AuditEntry>>>,
}

impl Consent {
    fn queue(&self) -> MutexGuard<'_, HashMap<String, Vec<AuditEntry>>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write what was queued while the device had no session. Stops at the
    /// first failure and keeps the rest, so the next call retries in order.
    fn flush(&self, sink: &dyn AuditSink, device: &str) -> Result<(), ConsentError> {
        let mut queue = self.queue();
        let Some(entries) = queue.get_mut(device) else {
            return Ok(());
        };
        while let Some(entry) = entries.first() {
            sink.append(device, entry.clone())
                .map_err(|_| ConsentError::Audit)?;
            entries.remove(0);
        }
        queue.remove(device);
        Ok(())
    }

    /// Append now, or queue when the device has no open session.
    fn record(&self, sink: &dyn AuditSink, device: &str, entry: AuditEntry) {
        if sink.append(device, entry.clone()).is_err() {
            self.queue()
                .entry(device.to_owned())
                .or_default()
                .push(entry);
        }
    }

    /// Decide whether the redacted turn may go to `endpoint` (F-LLM-04).
    /// Queued audit events are written first; if that fails nothing is sent (RL-10).
    pub fn check(
        &self,
        catalog: &CatalogState,
        sink: &dyn AuditSink,
        device: &str,
        endpoint: &Endpoint,
        redacted: &str,
    ) -> Result<Gate, ConsentError> {
        self.flush(sink, device)?;
        if endpoint.location != Location::Cloud {
            return Ok(Gate::Proceed);
        }
        if catalog.device(device)?.has_cloud_consent(&endpoint.id) {
            return Ok(Gate::Proceed);
        }
        Ok(Gate::Need(NeedConsent {
            device_id: device.to_owned(),
            endpoint_id: endpoint.id.to_string(),
            endpoint_name: endpoint.name.clone(),
            preview: preview_of(redacted),
        }))
    }

    /// Record the customer's answer. The audit event is written before the
    /// profile changes, so an agreement never exists without its record (RL-10).
    pub fn answer(
        &self,
        catalog: &CatalogState,
        sink: &dyn AuditSink,
        device: &str,
        endpoint: &EndpointId,
        allow: bool,
        now: OffsetDateTime,
    ) -> Result<Answer, ConsentError> {
        let entry = AuditEntry {
            ts: now,
            event_type: EventType::ConsentCloud,
            actor: Actor::User,
            payload: serde_json::json!({"endpoint_id": endpoint.as_str(), "allowed": allow}),
        };
        sink.append(device, entry)
            .map_err(|_| ConsentError::Audit)?;
        if !allow {
            return Ok(Answer::Declined);
        }
        catalog.record_consent(device, endpoint.clone(), now)?;
        Ok(Answer::Send)
    }

    /// Save a device's AI settings and audit what changed in redaction.
    pub fn change_settings(
        &self,
        catalog: &CatalogState,
        sink: &dyn AuditSink,
        device: &str,
        new: AiSettings,
        now: OffsetDateTime,
    ) -> Result<Catalog, ConsentError> {
        let old = catalog.device(device)?;
        let saved = catalog.set_device_ai(device, new)?;
        // Compare with what was stored, not what was typed: words are trimmed on save.
        let now_stored = catalog.device(device)?;
        let payloads = category_changes(&old.redaction_off, &now_stored.redaction_off)
            .into_iter()
            .chain(term_changes(
                &old.custom_terms,
                &now_stored.custom_terms,
                None,
            ))
            .collect::<Vec<_>>();
        for payload in payloads {
            self.record(sink, device, redaction_entry(now, payload));
        }
        Ok(saved)
    }

    /// Save a customer tag's custom words. Every device that carries the tag
    /// gets the audit event in its own session.
    pub fn change_tag_terms(
        &self,
        catalog: &CatalogState,
        sink: &dyn AuditSink,
        tag: &str,
        terms: Vec<String>,
        now: OffsetDateTime,
    ) -> Result<Catalog, ConsentError> {
        let before = catalog
            .catalog()
            .tags
            .into_iter()
            .find(|t| t.id == tag)
            .map(|t| t.custom_terms)
            .unwrap_or_default();
        let devices = catalog.devices_with_tag(tag)?;
        let saved = catalog.set_tag_terms(tag, terms.clone())?;
        let after = terms_after_clean(&saved, tag);
        for payload in term_changes(&before, &after, Some(tag)) {
            for device in &devices {
                self.record(sink, device, redaction_entry(now, payload.clone()));
            }
        }
        Ok(saved)
    }
}

fn terms_after_clean(catalog: &Catalog, tag: &str) -> Vec<String> {
    catalog
        .tags
        .iter()
        .find(|t| t.id == tag)
        .map(|t| t.custom_terms.clone())
        .unwrap_or_default()
}

fn redaction_entry(ts: OffsetDateTime, payload: serde_json::Value) -> AuditEntry {
    AuditEntry {
        ts,
        event_type: EventType::RedactionChanged,
        actor: Actor::User,
        payload,
    }
}

/// One payload per category whose switch changed. The word is never recorded
/// for custom terms; categories are named because they are fixed labels.
fn category_changes(old: &[String], new: &[String]) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    for name in new.iter().filter(|n| !old.contains(n)) {
        out.push(serde_json::json!({"kind": "category", "name": name, "enabled": false}));
    }
    for name in old.iter().filter(|n| !new.contains(n)) {
        out.push(serde_json::json!({"kind": "category", "name": name, "enabled": true}));
    }
    out
}

/// One payload per word added or removed. Only the action is recorded: a
/// custom word is often a customer name, and audit logs get exported.
fn term_changes(old: &[String], new: &[String], tag: Option<&str>) -> Vec<serde_json::Value> {
    let make = |action: &str| {
        let mut v = serde_json::json!({"kind": "term", "action": action});
        if let Some(tag) = tag {
            v["scope"] = "tag".into();
            v["tag"] = tag.into();
        }
        v
    };
    let added = new
        .iter()
        .filter(|t| !old.contains(t))
        .map(|_| make("added"));
    let removed = old
        .iter()
        .filter(|t| !new.contains(t))
        .map(|_| make("removed"));
    added.chain(removed).collect()
}

impl AuditSink for crate::device_session::DeviceSessions {
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError> {
        self.append_event(device, entry)
    }
}

/// What the device window sends for the "AI egress" section. camelCase on the wire.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiForm {
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub redaction_off: Vec<String>,
    #[serde(default)]
    pub custom_terms: Vec<String>,
}

fn settings_from(form: AiForm) -> Result<AiSettings, CatalogError> {
    let endpoint = match form.endpoint.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(id) => Some(
            EndpointId::new(id)
                .map_err(|e| CatalogError::new(format!("invalid endpoint id: {e}")))?,
        ),
    };
    Ok(AiSettings {
        endpoint,
        redaction_off: form.redaction_off,
        custom_terms: form.custom_terms,
    })
}

/// Tauri commands. They only forward to `Consent` and `CatalogState`.
mod commands {
    use std::sync::Arc;

    use tauri::State;

    use super::*;
    use crate::device_session::DeviceSessions;

    #[tauri::command]
    pub fn device_ai_set(
        id: String,
        form: AiForm,
        catalog: State<'_, CatalogState>,
        consent: State<'_, Consent>,
        sessions: State<'_, Arc<DeviceSessions>>,
    ) -> Result<Catalog, CatalogError> {
        let settings = settings_from(form)?;
        let now = OffsetDateTime::now_utc();
        Ok(consent.change_settings(&catalog, &**sessions, &id, settings, now)?)
    }

    #[tauri::command]
    pub fn tag_terms_set(
        id: String,
        terms: Vec<String>,
        catalog: State<'_, CatalogState>,
        consent: State<'_, Consent>,
        sessions: State<'_, Arc<DeviceSessions>>,
    ) -> Result<Catalog, CatalogError> {
        let now = OffsetDateTime::now_utc();
        Ok(consent.change_tag_terms(&catalog, &**sessions, &id, terms, now)?)
    }

    /// The window's answer to a `NeedConsent` event. The conversation (T56)
    /// resumes the turn on `send` and ends it as `declined` otherwise.
    #[tauri::command]
    pub fn consent_answer(
        device: String,
        endpoint_id: String,
        allow: bool,
        catalog: State<'_, CatalogState>,
        consent: State<'_, Consent>,
        sessions: State<'_, Arc<DeviceSessions>>,
    ) -> Result<Answer, CatalogError> {
        let endpoint = EndpointId::new(&endpoint_id)
            .map_err(|e| CatalogError::new(format!("invalid endpoint id: {e}")))?;
        let now = OffsetDateTime::now_utc();
        Ok(consent.answer(&catalog, &**sessions, &device, &endpoint, allow, now)?)
    }
}

pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CatalogState, DeviceForm};
    use serde_json::json;
    use serux_store::device::AiSettings;
    use serux_store::endpoints::{Endpoint, Location, Protocol, ToolSupport};
    use serux_store::testutil::TempDir;
    use serux_types::event::{Actor, EventType};
    use serux_types::ids::EndpointId;
    use std::sync::Mutex;
    use time::macros::datetime;

    fn now() -> time::OffsetDateTime {
        datetime!(2026-11-21 10:00:00 UTC)
    }

    fn eid(s: &str) -> EndpointId {
        EndpointId::new(s).unwrap()
    }

    fn endpoint(id: &str, location: Location) -> Endpoint {
        Endpoint {
            id: eid(id),
            name: format!("Name of {id}"),
            protocol: Protocol::Anthropic,
            base_url: "https://example.invalid".into(),
            model: "m".into(),
            location,
            key_ref: None,
            effort: None,
            compat: None,
            proxy: None,
            fallbacks: None,
            context_tokens: None,
            tools: ToolSupport::Yes,
        }
    }

    /// Records appended events; `fail` makes every append fail.
    #[derive(Default)]
    struct FakeSink {
        events: Mutex<Vec<(String, EventType, Actor, serde_json::Value)>>,
        fail: Mutex<Option<AuditError>>,
    }

    impl FakeSink {
        fn fail_with(&self, e: Option<AuditError>) {
            *self.fail.lock().unwrap() = e;
        }
        fn types(&self) -> Vec<EventType> {
            self.events.lock().unwrap().iter().map(|e| e.1).collect()
        }
        fn payload(&self, i: usize) -> serde_json::Value {
            self.events.lock().unwrap()[i].3.clone()
        }
    }

    impl AuditSink for FakeSink {
        fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError> {
            if let Some(e) = *self.fail.lock().unwrap() {
                return Err(e);
            }
            self.events.lock().unwrap().push((
                device.to_owned(),
                entry.event_type,
                entry.actor,
                entry.payload,
            ));
            Ok(())
        }
    }

    struct Rig {
        _dir: TempDir,
        catalog: CatalogState,
        sink: FakeSink,
        consent: Consent,
    }

    fn rig() -> Rig {
        let dir = TempDir::new();
        let catalog = CatalogState::open(dir.path().to_path_buf()).unwrap();
        catalog
            .create_device(DeviceForm {
                name: "Thor A".into(),
                ..DeviceForm::default()
            })
            .unwrap();
        Rig {
            _dir: dir,
            catalog,
            sink: FakeSink::default(),
            consent: Consent::default(),
        }
    }

    fn check(r: &Rig, ep: &Endpoint) -> Gate {
        r.consent
            .check(&r.catalog, &r.sink, "thor-a", ep, "hello")
            .unwrap()
    }

    #[test]
    fn a_private_endpoint_never_asks() {
        let r = rig();

        assert!(matches!(
            check(&r, &endpoint("lab", Location::Private)),
            Gate::Proceed
        ));
    }

    #[test]
    fn a_cloud_endpoint_without_consent_asks_and_sends_nothing() {
        let r = rig();

        match check(&r, &endpoint("c1", Location::Cloud)) {
            Gate::Need(n) => {
                assert_eq!(n.endpoint_id, "c1");
                assert_eq!(n.endpoint_name, "Name of c1");
                assert_eq!(n.preview.text, "hello");
                assert_eq!(n.preview.bytes, 5);
            }
            Gate::Proceed => panic!("must ask before the first send"),
        }
        assert!(r.sink.types().is_empty(), "asking writes no consent event");
    }

    #[test]
    fn refusing_sends_nothing_and_the_next_send_asks_again() {
        let r = rig();
        let c1 = endpoint("c1", Location::Cloud);
        check(&r, &c1);

        let out = r
            .consent
            .answer(&r.catalog, &r.sink, "thor-a", &eid("c1"), false, now())
            .unwrap();

        assert_eq!(out, Answer::Declined);
        assert_eq!(r.sink.types(), vec![EventType::ConsentCloud]);
        assert_eq!(
            r.sink.payload(0),
            json!({"endpoint_id": "c1", "allowed": false})
        );
        assert!(matches!(check(&r, &c1), Gate::Need(_)));
        assert!(r.catalog.device("thor-a").unwrap().cloud_consent.is_none());
    }

    #[test]
    fn agreeing_is_audited_saved_and_not_asked_again() {
        let r = rig();
        let c1 = endpoint("c1", Location::Cloud);

        let out = r
            .consent
            .answer(&r.catalog, &r.sink, "thor-a", &eid("c1"), true, now())
            .unwrap();

        assert_eq!(out, Answer::Send);
        assert_eq!(
            r.sink.payload(0),
            json!({"endpoint_id": "c1", "allowed": true})
        );
        assert_eq!(r.sink.events.lock().unwrap()[0].2, Actor::User);
        assert!(matches!(check(&r, &c1), Gate::Proceed));
    }

    #[test]
    fn agreement_survives_a_restart() {
        let r = rig();
        r.consent
            .answer(&r.catalog, &r.sink, "thor-a", &eid("c1"), true, now())
            .unwrap();

        let reopened = CatalogState::open(r._dir.path().to_path_buf()).unwrap();

        assert!(reopened
            .device("thor-a")
            .unwrap()
            .has_cloud_consent(&eid("c1")));
    }

    #[test]
    fn another_cloud_endpoint_asks_again() {
        let r = rig();
        r.consent
            .answer(&r.catalog, &r.sink, "thor-a", &eid("c1"), true, now())
            .unwrap();

        assert!(matches!(
            check(&r, &endpoint("c2", Location::Cloud)),
            Gate::Need(_)
        ));
    }

    #[test]
    fn when_the_audit_write_fails_the_agreement_is_not_stored() {
        let r = rig();
        r.sink.fail_with(Some(AuditError::Failed));

        let out = r
            .consent
            .answer(&r.catalog, &r.sink, "thor-a", &eid("c1"), true, now());

        assert!(out.is_err());
        assert!(r.catalog.device("thor-a").unwrap().cloud_consent.is_none());
    }

    #[test]
    fn a_short_preview_is_shown_whole_and_a_long_one_keeps_head_and_tail() {
        let short = preview_of("abc");
        assert_eq!(
            (short.text.as_str(), short.bytes, short.truncated),
            ("abc", 3, false)
        );

        let long = format!("HEAD{}TAIL", "x".repeat(10_000));
        let p = preview_of(&long);

        assert!(p.truncated);
        assert_eq!(p.bytes, long.len());
        assert!(p.text.starts_with("HEAD") && p.text.ends_with("TAIL"));
        assert!(p.text.len() <= PREVIEW_LIMIT + 64, "{}", p.text.len());
    }

    #[test]
    fn the_cut_never_splits_a_multibyte_character() {
        let long = "灵".repeat(5_000);

        let p = preview_of(&long);

        assert!(p.truncated);
        assert!(p.text.chars().all(|c| c == '灵' || !c.is_alphanumeric()));
    }

    #[test]
    fn exactly_the_limit_is_not_cut() {
        let p = preview_of(&"y".repeat(PREVIEW_LIMIT));

        assert!(!p.truncated);
    }

    fn settings(off: &[&str], terms: &[&str]) -> AiSettings {
        AiSettings {
            endpoint: None,
            redaction_off: off.iter().map(|s| (*s).to_owned()).collect(),
            custom_terms: terms.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn changing_settings_writes_one_event_per_category_and_word_without_the_word() {
        let r = rig();

        r.consent
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["auth_header"], &["falcon"]),
                now(),
            )
            .unwrap();
        r.consent
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&[], &["falcon", "osprey"]),
                now(),
            )
            .unwrap();

        assert_eq!(r.sink.types(), vec![EventType::RedactionChanged; 4]);
        assert_eq!(
            r.sink.payload(0),
            json!({"kind": "category", "name": "auth_header", "enabled": false})
        );
        assert_eq!(
            r.sink.payload(1),
            json!({"kind": "term", "action": "added"})
        );
        assert_eq!(
            r.sink.payload(2),
            json!({"kind": "category", "name": "auth_header", "enabled": true})
        );
        let all = format!("{:?}", r.sink.events.lock().unwrap());
        assert!(!all.contains("falcon") && !all.contains("osprey"));
    }

    #[test]
    fn saving_unchanged_settings_writes_no_event() {
        let r = rig();

        r.consent
            .change_settings(&r.catalog, &r.sink, "thor-a", settings(&[], &[]), now())
            .unwrap();

        assert!(r.sink.types().is_empty());
    }

    #[test]
    fn a_refused_change_writes_no_event() {
        let r = rig();

        let out = r.consent.change_settings(
            &r.catalog,
            &r.sink,
            "thor-a",
            settings(&["credential"], &[]),
            now(),
        );

        assert!(out.is_err());
        assert!(r.sink.types().is_empty());
    }

    #[test]
    fn a_change_without_an_open_session_is_kept_and_written_before_the_next_send() {
        let r = rig();
        r.sink.fail_with(Some(AuditError::NoSession));
        r.consent
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["known_token"], &[]),
                now(),
            )
            .unwrap();
        assert_eq!(
            r.catalog.device("thor-a").unwrap().redaction_off,
            vec!["known_token".to_owned()],
            "the setting itself is saved"
        );

        // A session opens: the next check writes the queued event first.
        r.sink.fail_with(None);
        check(&r, &endpoint("lab", Location::Private));

        assert_eq!(r.sink.types(), vec![EventType::RedactionChanged]);
        check(&r, &endpoint("lab", Location::Private));
        assert_eq!(r.sink.types().len(), 1, "written once");
    }

    #[test]
    fn a_send_is_refused_while_a_queued_event_cannot_be_written() {
        let r = rig();
        r.sink.fail_with(Some(AuditError::NoSession));
        r.consent
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["known_token"], &[]),
                now(),
            )
            .unwrap();
        r.sink.fail_with(Some(AuditError::Failed));

        let out = r.consent.check(
            &r.catalog,
            &r.sink,
            "thor-a",
            &endpoint("lab", Location::Private),
            "x",
        );

        assert!(out.is_err(), "RL-10: no bytes without the audit record");
    }

    #[test]
    fn custom_words_of_a_tag_are_audited_for_each_device_that_carries_it() {
        let r = rig();
        r.catalog.create_tag("Acme", None).unwrap();
        r.catalog
            .update_device(
                "thor-a",
                DeviceForm {
                    name: "Thor A".into(),
                    tags: vec!["acme".into()],
                    ..DeviceForm::default()
                },
            )
            .unwrap();

        r.consent
            .change_tag_terms(&r.catalog, &r.sink, "acme", vec!["falcon".into()], now())
            .unwrap();

        assert_eq!(r.sink.types(), vec![EventType::RedactionChanged]);
        assert_eq!(
            r.sink.payload(0),
            json!({"kind": "term", "action": "added", "scope": "tag", "tag": "acme"})
        );
        assert_eq!(
            r.catalog.custom_terms_of("thor-a").unwrap(),
            vec!["falcon".to_owned()]
        );
    }

    #[test]
    fn the_category_names_match_the_redactor() {
        use serux_agent::redact::Category;
        use serux_store::device::REDACTION_CATEGORIES;

        let from_redactor: Vec<(&str, bool)> = Category::ALL
            .iter()
            .map(|c| (c.label(), c.can_disable()))
            .collect();

        assert_eq!(from_redactor, REDACTION_CATEGORIES.to_vec());
    }
}
