//! Switching the permission mode (T141, DESIGN.md 4.8.1, F-PERM-01, F-PERM-02).

use std::sync::{Arc, Mutex};

use serux_store::testutil::TempDir;
use serux_types::event::{Actor, EventType};
use serux_types::permission::Mode;

use super::{switch, ModeBook, Switched};
use crate::ai_commands::Env;
use crate::audit_queue::{AuditEntry, AuditError, AuditQueue, AuditSink};
use crate::catalog::CatalogState;
use crate::checkpoint_state::ActionObserver;
use crate::conversation_sink::ConversationFiles;
use crate::device_session::DeviceSessions;
use serux_store::credential::{CredentialError, CredentialVault};
use std::path::Path;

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

fn queue() -> (TempDir, AuditQueue) {
    let dir = TempDir::new();
    let q = AuditQueue::open(dir.path()).unwrap();
    (dir, q)
}

#[test]
fn mode_the_device_default_applies_until_the_person_switches() {
    let book = ModeBook::default();
    assert_eq!(book.current("thor-a", Mode::Observe), Mode::Observe);
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
    book.set("thor-a", Mode::Auto);
    assert_eq!(book.current("thor-a", Mode::Observe), Mode::Auto);
    assert_eq!(book.current("other", Mode::Ask), Mode::Ask, "per device");
}

#[test]
fn mode_a_switch_writes_mode_changed_with_the_fields_and_then_takes_effect() {
    let (_dir, q) = queue();
    let (book, sink) = (ModeBook::default(), Sink::default());
    let done = switch(&book, &q, &sink, "thor-a", Mode::Ask, Mode::Observe).unwrap();
    assert_eq!(
        done,
        Some(Switched {
            from: Mode::Ask,
            to: Mode::Observe
        })
    );
    let seen = sink.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (device, entry) = &seen[0];
    assert_eq!(device, "thor-a");
    assert_eq!(entry.event_type, EventType::ModeChanged);
    assert_eq!(entry.actor, Actor::User);
    assert_eq!(entry.payload["from"], "ask");
    assert_eq!(entry.payload["to"], "observe");
    assert_eq!(entry.payload["scope"], "session");
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Observe);
}

#[test]
fn mode_when_the_event_cannot_be_written_the_mode_stays() {
    let (_dir, q) = queue();
    let book = ModeBook::default();
    let sink = Sink {
        refuse: true,
        ..Sink::default()
    };
    assert!(switch(&book, &q, &sink, "thor-a", Mode::Ask, Mode::Auto).is_err());
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
}

#[test]
fn mode_choosing_the_mode_in_force_writes_nothing() {
    let (_dir, q) = queue();
    let (book, sink) = (ModeBook::default(), Sink::default());
    assert_eq!(
        switch(&book, &q, &sink, "thor-a", Mode::Ask, Mode::Ask).unwrap(),
        None
    );
    assert!(sink.seen.lock().unwrap().is_empty());
}

#[test]
fn mode_auto_goes_back_to_the_default_when_a_connection_of_the_device_changes() {
    let dir = TempDir::new();
    let book = Arc::new(ModeBook::default());
    let files = Arc::new(ConversationFiles::with_modes(
        dir.path().to_path_buf(),
        Arc::clone(&book),
    ));
    book.set("thor-a", Mode::Auto);
    book.set("thor-b", Mode::Auto);
    files.connection_state("thor-a");
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
    assert_eq!(book.current("thor-b", Mode::Ask), Mode::Auto);
}

#[test]
fn mode_observe_survives_a_reconnect_and_a_new_conversation_forgets_it() {
    use crate::conversation_sink::AppSink;
    use serux_agent::sink::ConversationSink;
    let book = Arc::new(ModeBook::default());
    let env = Arc::new(BookEnv::over(&book));
    book.set("thor-a", Mode::Observe);
    env.conversation().connection_state("thor-a");
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Observe);
    AppSink::new(env).release();
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
}

/// An environment that owns its files but shares the mode book it is given.
struct BookEnv {
    dir: TempDir,
    catalog: CatalogState,
    queue: AuditQueue,
    sessions: DeviceSessions,
    files: ConversationFiles,
    modes: Arc<ModeBook>,
}

impl BookEnv {
    fn over(modes: &Arc<ModeBook>) -> Self {
        let dir = TempDir::new();
        let home = dir.path().to_path_buf();
        Self {
            catalog: CatalogState::open(home.clone()).unwrap(),
            queue: AuditQueue::open(&home).unwrap(),
            sessions: DeviceSessions::new(home.clone()),
            files: ConversationFiles::with_modes(home, Arc::clone(modes)),
            modes: Arc::clone(modes),
            dir,
        }
    }
}

impl Env for BookEnv {
    fn home(&self) -> &Path {
        self.dir.path()
    }
    fn catalog(&self) -> &CatalogState {
        &self.catalog
    }
    fn audit_queue(&self) -> &AuditQueue {
        &self.queue
    }
    fn sessions(&self) -> &DeviceSessions {
        &self.sessions
    }
    fn conversation(&self) -> &ConversationFiles {
        &self.files
    }
    fn modes(&self) -> &ModeBook {
        &self.modes
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        Ok(serux_store::testutil::mock_vault())
    }
}

#[test]
fn two_envs_over_one_book_see_the_same_mode() {
    let book = Arc::new(ModeBook::default());
    let (a, b) = (BookEnv::over(&book), BookEnv::over(&book));
    assert_eq!(b.bound_connection(), None);

    a.modes().set("thor-a", Mode::Auto);

    assert_eq!(b.modes().current("thor-a", Mode::Ask), Mode::Auto);
    // A connection going away is heard through the files of either env.
    crate::checkpoint_state::ActionObserver::connection_state(&b.files, "thor-a");
    assert_eq!(a.modes().current("thor-a", Mode::Ask), Mode::Ask);
}
