//! Rules in the settings window (T143, DESIGN.md 4.8.3, 4.13.3, F-PERM-07).

use std::sync::Mutex;

use serux_policy::Rule;
use serux_store::rules::StoredRule;
use serux_store::testutil::TempDir;
use serux_types::event::EventType;
use serux_types::ids::DeviceId;
use serux_types::permission::{RuleDecision, RuleLayer};

use super::{list, remove, RuleError, Stores};
use crate::audit_queue::{AuditEntry, AuditError, AuditQueue, AuditSink};
use crate::catalog::{CatalogState, DeviceForm};
use crate::conversation_sink::ConversationFiles;

#[derive(Default)]
struct Sink {
    seen: Mutex<Vec<(String, AuditEntry)>>,
    refuse: bool,
}

impl AuditSink for Sink {
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError> {
        if self.refuse {
            return Err(AuditError::Failed);
        }
        self.seen.lock().unwrap().push((device.to_owned(), entry));
        Ok(())
    }
}

fn stored(id: &str, pattern: &str) -> StoredRule {
    StoredRule {
        id: id.to_owned(),
        decision: RuleDecision::Allow,
        console: Some("linux_shell".to_owned()),
        pattern: pattern.to_owned(),
        note: None,
    }
}

struct World {
    dir: TempDir,
    catalog: CatalogState,
    files: ConversationFiles,
    queue: AuditQueue,
}

impl World {
    fn new() -> Self {
        let dir = TempDir::new();
        let catalog = CatalogState::open(dir.path().to_path_buf()).unwrap();
        catalog
            .create_device(DeviceForm {
                name: "Thor A".into(),
                ..DeviceForm::default()
            })
            .unwrap();
        let files = ConversationFiles::new(dir.path().to_path_buf());
        let queue = AuditQueue::open(dir.path()).unwrap();
        // One rule in each layer a person can delete from.
        serux_store::rules::save(dir.path(), &[stored("user-allow-ls", "ls *")]).unwrap();
        catalog
            .add_device_rule(
                &DeviceId::new("thor-a").unwrap(),
                stored("dev-allow-df", "df *"),
            )
            .unwrap();
        files.add_session_rule(Rule {
            id: "session-allow-mkdir".to_owned(),
            decision: RuleDecision::Allow,
            console: None,
            pattern: "mkdir *".to_owned(),
            note: String::new(),
            layer: RuleLayer::Session,
        });
        Self {
            dir,
            catalog,
            files,
            queue,
        }
    }

    fn stores(&self) -> Stores<'_> {
        Stores {
            home: self.dir.path(),
            catalog: &self.catalog,
            files: vec![&self.files],
            queue: &self.queue,
        }
    }
}

#[test]
fn every_layer_is_listed_with_its_own_name_and_the_device_it_belongs_to() {
    let w = World::new();
    let view = list(&w.stores());
    let rows: Vec<(&str, &str)> = view.rows.iter().map(|r| (r.layer, r.id.as_str())).collect();
    assert_eq!(
        rows,
        [
            ("user", "user-allow-ls"),
            ("device", "dev-allow-df"),
            ("session", "session-allow-mkdir")
        ]
    );
    let device = &view.rows[1];
    assert_eq!(device.device.as_deref(), Some("thor-a"));
    assert_eq!(device.device_name.as_deref(), Some("Thor A"));
    assert!(
        view.builtin > 0,
        "the built-in table is counted, not listed"
    );
}

#[test]
fn removing_a_rule_writes_rule_changed_first_and_then_removes_it() {
    let w = World::new();
    let sink = Sink::default();
    let view = remove(&w.stores(), &sink, "user", None, "user-allow-ls").unwrap();

    assert!(view.rows.iter().all(|r| r.id != "user-allow-ls"));
    let seen = sink.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1.event_type, EventType::RuleChanged);
    assert_eq!(seen[0].1.payload["op"], "remove");
    assert_eq!(seen[0].1.payload["layer"], "user");
    assert_eq!(seen[0].1.payload["rule_id"], "user-allow-ls");
    assert!(serux_store::rules::load(w.dir.path())
        .unwrap()
        .rules
        .is_empty());
}

#[test]
fn a_device_rule_is_removed_from_that_device_and_audited_under_it() {
    let w = World::new();
    let sink = Sink::default();
    remove(&w.stores(), &sink, "device", Some("thor-a"), "dev-allow-df").unwrap();
    assert!(w.catalog.device("thor-a").unwrap().rules.is_empty());
    assert_eq!(sink.seen.lock().unwrap()[0].0, "thor-a");
}

#[test]
fn a_session_rule_is_removed_from_memory() {
    let w = World::new();
    let sink = Sink::default();
    remove(&w.stores(), &sink, "session", None, "session-allow-mkdir").unwrap();
    assert!(w.files.session_rules().is_empty());
}

#[test]
fn the_built_in_and_organisation_layers_cannot_be_removed() {
    let w = World::new();
    let sink = Sink::default();
    for layer in ["builtin", "org", "nonsense"] {
        let err = remove(&w.stores(), &sink, layer, None, "anything").unwrap_err();
        assert_eq!(err, RuleError::NotRemovable, "{layer}");
    }
    assert!(sink.seen.lock().unwrap().is_empty());
}

#[test]
fn a_rule_that_is_not_there_is_not_found_and_nothing_is_audited() {
    let w = World::new();
    let sink = Sink::default();
    let err = remove(&w.stores(), &sink, "user", None, "nope").unwrap_err();
    assert_eq!(err, RuleError::NotFound);
    assert!(sink.seen.lock().unwrap().is_empty());
}

#[test]
fn when_the_audit_cannot_be_written_the_rule_stays() {
    let w = World::new();
    let sink = Sink {
        refuse: true,
        ..Sink::default()
    };
    let err = remove(&w.stores(), &sink, "user", None, "user-allow-ls").unwrap_err();
    assert_eq!(err, RuleError::Audit);
    assert_eq!(
        serux_store::rules::load(w.dir.path()).unwrap().rules.len(),
        1
    );
}

#[test]
fn a_user_file_that_cannot_be_read_is_shown_as_a_problem_and_no_rule_is_listed_from_it() {
    let w = World::new();
    std::fs::write(w.dir.path().join("rules.toml"), "not toml [[[").unwrap();
    let view = list(&w.stores());
    assert!(view.problem.is_some());
    assert!(view.rows.iter().all(|r| r.layer != "user"));
}
