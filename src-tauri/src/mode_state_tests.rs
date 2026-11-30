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

// ---- one book, several tabs (ADR-0062 B15) -----------------------------------

#[test]
fn mode_a_tab_resets_its_device_only_when_no_other_tab_holds_it() {
    let book = ModeBook::default();
    book.bind("ssh:1", "thor-a");
    book.bind("com:1", "thor-a");
    book.set("thor-a", Mode::Observe);
    book.set("thor-b", Mode::Observe);

    book.reset_for(Some("ssh:1"));
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Observe);
    book.unbind("com:1");
    book.reset_for(Some("ssh:1"));
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
    assert_eq!(
        book.current("thor-b", Mode::Ask),
        Mode::Observe,
        "a tab resets its own device only"
    );
}

#[test]
fn mode_the_general_reset_keeps_the_devices_a_tab_holds() {
    let book = ModeBook::default();
    book.bind("ssh:1", "thor-a");
    book.set("thor-a", Mode::Observe);
    book.set("thor-b", Mode::Observe);

    book.reset_for(None);

    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Observe);
    assert_eq!(book.current("thor-b", Mode::Ask), Mode::Ask);
}

#[test]
fn mode_the_last_tab_of_a_device_letting_go_clears_it_and_tells_the_window() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let book = ModeBook::default();
    let told = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&told);
    book.set_notifier(Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    book.bind("ssh:1", "thor-a");
    book.bind("com:1", "thor-a");
    book.set("thor-a", Mode::Observe);
    assert_eq!(told.load(Ordering::SeqCst), 1);

    book.unbind("ssh:1");
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Observe);
    assert_eq!(told.load(Ordering::SeqCst), 1, "nothing changed");
    book.unbind("com:1");
    assert_eq!(book.current("thor-a", Mode::Ask), Mode::Ask);
    assert_eq!(told.load(Ordering::SeqCst), 2);
    book.unbind("com:1");
    assert_eq!(told.load(Ordering::SeqCst), 2, "a second time is quiet");
}
