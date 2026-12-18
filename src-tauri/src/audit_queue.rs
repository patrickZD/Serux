//! The queue of audit events that wait for a conversation directory, and the
//! audited changes to a device's redaction settings (DESIGN.md 4.11, F-DEV-07,
//! RL-08, RL-10).
//!
//! Before ADR-0048 this module also held the first-send consent for `cloud`
//! endpoints; that check and its audit event are gone. What is left is the
//! queue and the settings changes, which still must be audited (RL-10).

use std::fmt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serux_store::device::AiSettings;
use serux_types::event::{Actor, EventType};
use serux_types::ids::EndpointId;
use time::OffsetDateTime;

use crate::catalog::{Catalog, CatalogError, CatalogState};
use crate::pending_events::{PendingFile, Queued};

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
    /// There is no conversation directory yet (or, for a device event, no open
    /// session), so there is no audit log to write to. The event is queued.
    NoSession,
    /// The log exists but the write failed: the caller refuses (RL-10).
    Failed,
}

/// Where audit events go: the active conversation's log, or `NoSession` when
/// there is none yet.
pub trait AuditSink {
    /// `device` is empty (`NO_DEVICE`) for a conversation without a device.
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError>;
}

/// Where the commands that change device settings write their audit events:
/// the most recently used open conversation (ADR-0062 B18). Managed state.
pub struct DeviceAuditSink(pub std::sync::Arc<dyn AuditSink + Send + Sync>);

/// The `device` value of a conversation that has none.
pub const NO_DEVICE: &str = "";

#[derive(Debug)]
pub enum QueueError {
    /// The audit record could not be written, so nothing may be sent (RL-10).
    Audit,
    Catalog(CatalogError),
}

impl fmt::Display for QueueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            QueueError::Audit => write!(f, "the audit record could not be written"),
            QueueError::Catalog(e) => write!(f, "{}", e.message),
        }
    }
}

impl From<CatalogError> for QueueError {
    fn from(e: CatalogError) -> Self {
        QueueError::Catalog(e)
    }
}

impl From<QueueError> for CatalogError {
    fn from(e: QueueError) -> Self {
        match e {
            QueueError::Catalog(c) => c,
            QueueError::Audit => CatalogError::new(e.to_string()),
        }
    }
}

/// Events waiting for a session to be written into, per device. Mirrored in
/// `pending-events.jsonl` so a crash loses nothing (DESIGN.md 4.13).
pub struct AuditQueue {
    file: PendingFile,
    pending: Mutex<Vec<Queued>>,
}

impl AuditQueue {
    /// Read the queue a previous run left in `home`. A queue file that cannot
    /// be read stops the caller: dropping it would lose audit events.
    pub fn open(home: &Path) -> Result<Self, QueueError> {
        let file = PendingFile::in_home(home);
        let pending = file.load().map_err(|_| QueueError::Audit)?;
        Ok(AuditQueue {
            file,
            pending: Mutex::new(pending),
        })
    }

    fn queue(&self) -> MutexGuard<'_, Vec<Queued>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Write what was queued while no conversation directory existed, in the
    /// order it happened, whatever device it belongs to (DESIGN.md 4.9.13).
    /// Stops at the first failure and keeps the rest, so the next call retries
    /// in order. The file shrinks only after the events were written.
    pub fn flush(&self, sink: &dyn AuditSink) -> Result<(), QueueError> {
        let mut queue = self.queue();
        let mut failed = false;
        let mut written = 0;
        while let Some(q) = queue.first() {
            if sink.append(&q.device, q.entry.clone()).is_err() {
                failed = true;
                break;
            }
            queue.remove(0);
            written += 1;
        }
        if written > 0 {
            self.file.rewrite(&queue).map_err(|_| QueueError::Audit)?;
        }
        if failed {
            return Err(QueueError::Audit);
        }
        Ok(())
    }

    /// The audit event of a change made outside a turn (a rule deleted in the
    /// settings): written now, or queued when the device has no open session.
    pub fn record_change(
        &self,
        sink: &dyn AuditSink,
        device: &str,
        entry: AuditEntry,
    ) -> Result<(), QueueError> {
        self.record(sink, device, entry)
    }

    /// Append now, or queue on disk when the device has no open session.
    /// Fails when the queue cannot be written: the change must not be
    /// acknowledged without an audit trail (RL-10).
    fn record(
        &self,
        sink: &dyn AuditSink,
        device: &str,
        entry: AuditEntry,
    ) -> Result<(), QueueError> {
        match sink.append(device, entry.clone()) {
            Ok(()) => return Ok(()),
            // A conversation directory exists but its log cannot be written:
            // refuse, do not hide it in the queue (RL-10).
            Err(AuditError::Failed) => return Err(QueueError::Audit),
            Err(AuditError::NoSession) => {}
        }
        self.file
            .append(device, &entry)
            .map_err(|_| QueueError::Audit)?;
        self.queue().push(Queued {
            device: device.to_owned(),
            entry,
        });
        Ok(())
    }

    /// Save a device's AI settings and audit what changed in redaction.
    pub fn change_settings(
        &self,
        catalog: &CatalogState,
        sink: &dyn AuditSink,
        device: &str,
        new: AiSettings,
        now: OffsetDateTime,
    ) -> Result<Catalog, QueueError> {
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
        let recorded = payloads
            .into_iter()
            .try_for_each(|p| self.record(sink, device, redaction_entry(now, p)));
        if let Err(e) = recorded {
            // No audit trail, so the change is not acknowledged: put the old settings back.
            let _ = catalog.set_device_ai(device, settings_of(&old));
            return Err(e);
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
    ) -> Result<Catalog, QueueError> {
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
        let recorded = term_changes(&before, &after, Some(tag))
            .iter()
            .flat_map(|p| devices.iter().map(move |d| (d, p)))
            .try_for_each(|(d, p)| self.record(sink, d, redaction_entry(now, p.clone())));
        if let Err(e) = recorded {
            let _ = catalog.set_tag_terms(tag, before);
            return Err(e);
        }
        Ok(saved)
    }
}

fn settings_of(d: &serux_store::device::Device) -> AiSettings {
    AiSettings {
        endpoint: d.endpoint.clone(),
        redaction_off: d.redaction_off.clone(),
        custom_terms: d.custom_terms.clone(),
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
        // An end Stop already wrote for an action is not written a second time.
        let seen = self
            .actions()
            .observe_entry(device, entry.event_type, &entry.payload);
        if seen == crate::action_ledger::Observed::Skip {
            return Ok(());
        }
        // Checkpoints (T146): the observer hears an action event before it is
        // written, so a checkpoint comes before the approval card, and after.
        let Some(observer) = self.action_observer() else {
            return self.append_event(device, entry);
        };
        let (event_type, payload) = (entry.event_type, entry.payload.clone());
        observer.before(event_type, &payload);
        let done = self.append_event(device, entry);
        if done.is_ok() {
            observer.after(event_type, &payload);
        }
        done
    }
}

/// Feeds the events of an AI action to a device's audit log (T126, RL-10).
/// `NoSession` counts as a failure: with no log to write to, the action is refused.
pub struct ActionAudit<'a> {
    pub sink: &'a (dyn AuditSink + Sync),
    pub device: &'a str,
    /// The conversation that asked; written as the optional `conversation_id`
    /// payload key (DESIGN.md 4.13.3), omitted when `None`.
    pub conversation: Option<&'a str>,
    /// The target connection was linked with `@` from another tab (ADR-0069):
    /// the event says so with `linked: true`.
    pub linked: bool,
}

impl serux_console::ActionLog for ActionAudit<'_> {
    fn append(&self, event: serux_console::ActionEvent) -> Result<(), serux_console::AuditFailure> {
        let mut payload = event.payload;
        if let Some(map) = payload.as_object_mut() {
            // The store keeps `action_id` in the payload until the sinks take it as a field.
            map.insert("action_id".into(), serde_json::json!(event.action_id));
            map.insert("connection".into(), serde_json::json!(event.connection));
            if let Some(id) = self.conversation {
                map.insert("conversation_id".into(), serde_json::json!(id));
            }
            if self.linked {
                map.insert("linked".into(), serde_json::json!(true));
            }
        }
        let entry = AuditEntry {
            ts: OffsetDateTime::now_utc(),
            event_type: event.event_type,
            actor: event.actor,
            payload,
        };
        self.sink
            .append(self.device, entry)
            .map_err(|_| serux_console::AuditFailure)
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

/// Tauri commands. They only forward to `AuditQueue` and `CatalogState`.
mod commands {

    use tauri::State;

    use super::*;

    #[tauri::command]
    pub fn device_ai_set(
        id: String,
        form: AiForm,
        catalog: State<'_, CatalogState>,
        queue: State<'_, AuditQueue>,
        sink: State<'_, DeviceAuditSink>,
    ) -> Result<Catalog, CatalogError> {
        let settings = settings_from(form)?;
        let now = OffsetDateTime::now_utc();
        Ok(queue.change_settings(&catalog, &*sink.0, &id, settings, now)?)
    }

    #[tauri::command]
    pub fn tag_terms_set(
        id: String,
        terms: Vec<String>,
        catalog: State<'_, CatalogState>,
        queue: State<'_, AuditQueue>,
        sink: State<'_, DeviceAuditSink>,
    ) -> Result<Catalog, CatalogError> {
        let now = OffsetDateTime::now_utc();
        Ok(queue.change_tag_terms(&catalog, &*sink.0, &id, terms, now)?)
    }
}

pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CatalogState, DeviceForm};
    use serde_json::json;
    use serux_store::device::AiSettings;
    use serux_store::testutil::TempDir;
    use serux_types::event::{Actor, EventType};
    use std::sync::Mutex;
    use time::macros::datetime;

    fn now() -> time::OffsetDateTime {
        datetime!(2026-11-21 10:00:00 UTC)
    }

    /// Records appended events; `fail` makes every append fail.
    #[derive(Default)]
    struct FakeSink {
        events: Mutex<Vec<(String, EventType, Actor, serde_json::Value)>>,
        fail: Mutex<Option<AuditError>>,
        ok_left: Mutex<Option<usize>>,
    }

    impl FakeSink {
        fn fail_with(&self, e: Option<AuditError>) {
            *self.fail.lock().unwrap() = e;
        }
        /// Let `n` more appends succeed, then fail every one.
        fn fail_after(&self, n: usize) {
            *self.ok_left.lock().unwrap() = Some(n);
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
            if let Some(left) = self.ok_left.lock().unwrap().as_mut() {
                if *left == 0 {
                    return Err(AuditError::Failed);
                }
                *left -= 1;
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
        queue: AuditQueue,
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
        let queue = AuditQueue::open(dir.path()).unwrap();
        Rig {
            _dir: dir,
            catalog,
            sink: FakeSink::default(),
            queue,
        }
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

        r.queue
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["auth_header"], &["falcon"]),
                now(),
            )
            .unwrap();
        r.queue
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

        r.queue
            .change_settings(&r.catalog, &r.sink, "thor-a", settings(&[], &[]), now())
            .unwrap();

        assert!(r.sink.types().is_empty());
    }

    #[test]
    fn a_refused_change_writes_no_event() {
        let r = rig();

        let out = r.queue.change_settings(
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
        r.queue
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

        // A session opens: the next flush writes the queued event first.
        r.sink.fail_with(None);
        r.queue.flush(&r.sink).unwrap();

        assert_eq!(r.sink.types(), vec![EventType::RedactionChanged]);
        r.queue.flush(&r.sink).unwrap();
        assert_eq!(r.sink.types().len(), 1, "written once");
    }

    #[test]
    fn a_send_is_refused_while_a_queued_event_cannot_be_written() {
        let r = rig();
        r.sink.fail_with(Some(AuditError::NoSession));
        r.queue
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["known_token"], &[]),
                now(),
            )
            .unwrap();
        r.sink.fail_with(Some(AuditError::Failed));

        let out = r.queue.flush(&r.sink);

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

        r.queue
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

    fn queue_file(r: &Rig) -> std::path::PathBuf {
        r._dir.path().join(crate::pending_events::PENDING_FILE)
    }

    /// Change a term while the device has no session, so the event is queued.
    fn queue_a_term_event(r: &Rig) {
        r.sink.fail_with(Some(AuditError::NoSession));
        r.queue
            .change_settings(
                &r.catalog,
                &r.sink,
                "thor-a",
                settings(&["known_token"], &["falcon-secret"]),
                now(),
            )
            .unwrap();
    }

    #[test]
    fn a_queued_event_survives_a_crash_and_is_flushed_by_a_new_instance() {
        let mut r = rig();
        queue_a_term_event(&r);
        // Crash: the in-memory state is gone, only the file is left.
        r.queue = AuditQueue::open(r._dir.path()).unwrap();
        r.sink.fail_with(None);

        r.queue.flush(&r.sink).unwrap();

        assert_eq!(
            r.sink.types(),
            vec![EventType::RedactionChanged, EventType::RedactionChanged]
        );
        assert!(!queue_file(&r).exists(), "truncated after the flush");
    }

    #[test]
    fn the_queue_file_never_holds_a_custom_word() {
        let r = rig();
        queue_a_term_event(&r);

        let text = std::fs::read_to_string(queue_file(&r)).unwrap();

        assert!(!text.contains("falcon-secret"), "{text}");
        assert_eq!(text.lines().count(), 2, "one category, one term: {text}");
    }

    #[test]
    fn a_new_instance_refuses_the_send_while_the_flush_fails_and_keeps_the_file() {
        let mut r = rig();
        queue_a_term_event(&r);
        r.queue = AuditQueue::open(r._dir.path()).unwrap();
        r.sink.fail_with(Some(AuditError::Failed));

        let out = r.queue.flush(&r.sink);

        assert!(out.is_err(), "RL-10");
        assert_eq!(
            std::fs::read_to_string(queue_file(&r))
                .unwrap()
                .lines()
                .count(),
            2,
            "nothing is dropped until written"
        );
    }

    #[test]
    fn a_partial_flush_keeps_only_the_events_not_yet_written() {
        let mut r = rig();
        queue_a_term_event(&r);
        r.queue = AuditQueue::open(r._dir.path()).unwrap();
        r.sink.fail_with(None);
        r.sink.fail_after(1);

        assert!(r.queue.flush(&r.sink).is_err());

        assert_eq!(r.sink.types().len(), 1);
        let left = std::fs::read_to_string(queue_file(&r)).unwrap();
        assert_eq!(left.lines().count(), 1, "{left}");
    }

    #[test]
    fn the_queue_merges_into_the_conversation_log_in_order_across_devices() {
        let r = rig();
        r.catalog
            .create_device(DeviceForm {
                name: "Thor B".into(),
                ..DeviceForm::default()
            })
            .unwrap();
        r.sink.fail_with(Some(AuditError::NoSession));
        for (device, off) in [("thor-a", "known_token"), ("thor-b", "known_token")] {
            r.queue
                .change_settings(&r.catalog, &r.sink, device, settings(&[off], &[]), now())
                .unwrap();
        }
        r.queue
            .change_settings(&r.catalog, &r.sink, "thor-a", settings(&[], &[]), now())
            .unwrap();

        // The conversation directory now exists: flush writes all three, once.
        r.sink.fail_with(None);
        r.queue.flush(&r.sink).unwrap();
        r.queue.flush(&r.sink).unwrap();

        let devices: Vec<String> = r
            .sink
            .events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.0.clone())
            .collect();
        assert_eq!(devices, ["thor-a", "thor-b", "thor-a"]);
        assert!(!queue_file(&r).exists(), "an empty queue removes the file");
    }

    #[test]
    fn a_change_is_not_acknowledged_when_the_queue_cannot_be_written() {
        let r = rig();
        // A directory in the file's place makes every append fail.
        std::fs::create_dir(queue_file(&r)).unwrap();
        r.sink.fail_with(Some(AuditError::NoSession));

        let out = r.queue.change_settings(
            &r.catalog,
            &r.sink,
            "thor-a",
            settings(&["known_token"], &[]),
            now(),
        );

        assert!(out.is_err());
        assert!(
            r.catalog.device("thor-a").unwrap().redaction_off.is_empty(),
            "the old settings are put back"
        );
    }

    #[test]
    fn a_change_is_reverted_and_not_queued_when_the_open_conversation_log_fails() {
        let r = rig();
        // `Failed` means a conversation directory exists but its log cannot be
        // written: queuing would hide that, so the change is refused (DESIGN 4.9.13).
        r.sink.fail_with(Some(AuditError::Failed));

        let out = r.queue.change_settings(
            &r.catalog,
            &r.sink,
            "thor-a",
            settings(&["known_token"], &[]),
            now(),
        );

        assert!(out.is_err());
        assert!(r.catalog.device("thor-a").unwrap().redaction_off.is_empty());
        assert!(!queue_file(&r).exists(), "nothing was queued");
    }

    #[test]
    fn an_unreadable_queue_file_stops_open_instead_of_dropping_events() {
        let r = rig();
        std::fs::write(
            queue_file(&r),
            "{not json}
",
        )
        .unwrap();

        assert!(AuditQueue::open(r._dir.path()).is_err());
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

    fn approved_ls() -> serux_policy::Approved<serux_policy::AiAction> {
        use serux_policy::{ConsoleAccepts, Context, Nonce, Outcome, Source};
        let ctx = Context {
            mode: serux_types::permission::Mode::Auto,
            console: ConsoleAccepts::Yes,
            console_kind: serux_policy::LINUX_SHELL,
            rules: &[],
            profile: &[],
        };
        let action = serux_policy::AiAction {
            id: "act-1".into(),
            connection: "ssh:thor".into(),
            command: "ls".into(),
        };
        let mut book = serux_policy::ApprovalBook::default();
        match book
            .submit(action, Source::Ai, &ctx, Nonce::from_random([1; 16]))
            .unwrap()
            .1
        {
            Outcome::Approved(a) => a,
            other => panic!("wanted approved, got {other:?}"),
        }
    }

    fn plan_ls() -> serux_console::SendPlan {
        serux_console::SendPlan {
            channel: serux_console::Channel::Serial,
            wire: b"ls\n".to_vec(),
            sent_text: "ls\n".into(),
            write_owner: "ai".into(),
        }
    }

    #[test]
    fn audit_action_events_reach_the_device_log_with_the_action_id() {
        use serux_transport::mem_link::ConsoleMode;
        let sink = FakeSink::default();
        let link = serux_transport::MemLink::new(ConsoleMode::Silent);
        let log = ActionAudit {
            sink: &sink,
            device: "thor",
            conversation: None,
            linked: false,
        };

        serux_console::execute(approved_ls(), plan_ls(), &*link, &log).unwrap();

        assert_eq!(
            sink.types(),
            vec![EventType::ActionApproved, EventType::ActionStarted]
        );
        assert_eq!(sink.payload(1)["action_id"], "act-1");
        assert_eq!(link.written(), b"ls\n");
    }

    #[test]
    fn audit_action_refused_when_the_log_cannot_be_written() {
        use serux_transport::mem_link::ConsoleMode;
        for e in [AuditError::Failed, AuditError::NoSession] {
            let sink = FakeSink::default();
            sink.fail_with(Some(e));
            let link = serux_transport::MemLink::new(ConsoleMode::Silent);
            let log = ActionAudit {
                sink: &sink,
                device: "thor",
                conversation: None,
                linked: false,
            };

            let r = serux_console::execute(approved_ls(), plan_ls(), &*link, &log);

            assert!(matches!(r, Err(serux_console::ExecError::Audit)));
            assert!(link.written().is_empty());
        }
    }

    #[test]
    fn audit_action_events_carry_conversation_id() {
        use serux_transport::mem_link::ConsoleMode;
        let sink = FakeSink::default();
        let link = serux_transport::MemLink::new(ConsoleMode::Silent);
        let log = ActionAudit {
            sink: &sink,
            device: "thor",
            conversation: Some("conv-1"),
            linked: false,
        };

        serux_console::execute(approved_ls(), plan_ls(), &*link, &log).unwrap();

        assert_eq!(sink.payload(0)["conversation_id"], "conv-1");
        assert_eq!(sink.payload(1)["conversation_id"], "conv-1");
    }

    #[test]
    fn audit_action_events_omit_conversation_id_when_there_is_none() {
        use serux_transport::mem_link::ConsoleMode;
        let sink = FakeSink::default();
        let link = serux_transport::MemLink::new(ConsoleMode::Silent);
        let log = ActionAudit {
            sink: &sink,
            device: "thor",
            conversation: None,
            linked: false,
        };

        serux_console::execute(approved_ls(), plan_ls(), &*link, &log).unwrap();

        assert!(sink.payload(1).get("conversation_id").is_none());
    }
}
