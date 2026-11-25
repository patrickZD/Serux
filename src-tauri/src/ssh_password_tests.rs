//! Tests of saving, using, listing and deleting SSH passwords (T110, ADR-0050,
//! AC-154 to AC-157). The catalog is a real one in a temporary home; the store
//! is a fake that keeps values in memory and can be told to fail.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serux_store::credential::CredentialError;
use serux_store::meta::CredentialRef;
use serux_store::ssh_password::SshTarget;
use serux_store::testutil::TempDir;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use super::*;
use crate::catalog::{CatalogState, DeviceForm};

const CANARY: &str = "CANARY-ssh-save-7c41e0";

#[derive(Default)]
struct FakeStore {
    values: Mutex<HashMap<String, Vec<u8>>>,
    temporary: bool,
    fail_save: AtomicBool,
    fail_load: AtomicBool,
    fail_delete: AtomicBool,
}

impl FakeStore {
    fn has(&self, r: &CredentialRef) -> bool {
        self.values.lock().unwrap().contains_key(&r.to_string())
    }
    fn put(&self, r: &CredentialRef, v: &[u8]) {
        self.values
            .lock()
            .unwrap()
            .insert(r.to_string(), v.to_vec());
    }
}

fn locked() -> CredentialError {
    CredentialError::Unavailable("the store is locked".into())
}

impl PasswordStore for FakeStore {
    fn persistent(&self) -> bool {
        !self.temporary
    }
    fn save(&self, r: &CredentialRef, secret: &WriteBytes) -> Result<(), CredentialError> {
        if self.fail_save.load(Ordering::SeqCst) {
            return Err(locked());
        }
        self.put(r, secret.as_slice());
        Ok(())
    }
    fn load(&self, r: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(locked());
        }
        match self.values.lock().unwrap().get(&r.to_string()) {
            Some(v) => Ok(WriteBytes::secret(v.clone())),
            None => Err(CredentialError::NotFound),
        }
    }
    fn delete(&self, r: &CredentialRef) -> Result<(), CredentialError> {
        if self.fail_delete.load(Ordering::SeqCst) {
            return Err(locked());
        }
        self.values.lock().unwrap().remove(&r.to_string());
        Ok(())
    }
}

struct Rig {
    home: TempDir,
    catalog: CatalogState,
    store: std::sync::Arc<FakeStore>,
}

impl Rig {
    fn new() -> Self {
        let home = TempDir::new();
        let catalog = CatalogState::open(home.path().to_path_buf()).unwrap();
        for name in ["Thor A", "Thor B"] {
            catalog
                .create_device(DeviceForm {
                    name: name.into(),
                    ..DeviceForm::default()
                })
                .unwrap();
        }
        Self {
            home,
            catalog,
            store: std::sync::Arc::new(FakeStore::default()),
        }
    }

    fn save(&self, device: &str, target: &SshTarget, password: &str) -> Result<(), String> {
        save_password(
            &self.catalog,
            &*self.store,
            &dev(device),
            target,
            password.as_bytes(),
        )
    }

    fn indexed(&self, device: &str) -> Vec<SshTarget> {
        self.catalog.ssh_passwords_of(&dev(device)).unwrap()
    }
}

fn dev(id: &str) -> DeviceId {
    DeviceId::new(id).unwrap()
}

fn root() -> SshTarget {
    SshTarget::new("root", "10.0.0.5", 22)
}

fn files_under(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                found.push((path, bytes));
            }
        }
    }
    found
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

// ---- saving ----------------------------------------------------------------

#[test]
fn ssh_password_saving_writes_the_store_and_the_index() {
    let r = Rig::new();

    r.save("thor-a", &root(), CANARY).unwrap();

    assert!(r.store.has(&root().credential_ref(&dev("thor-a"))));
    assert_eq!(r.indexed("thor-a"), [root()]);
    assert!(r.indexed("thor-b").is_empty());
}

#[test]
fn ssh_password_saving_twice_keeps_one_entry_and_the_newer_password() {
    let r = Rig::new();
    r.save("thor-a", &root(), "first").unwrap();

    r.save("thor-a", &root(), "second").unwrap();

    assert_eq!(r.indexed("thor-a").len(), 1);
    let loaded = r
        .store
        .load(&root().credential_ref(&dev("thor-a")))
        .unwrap();
    assert_eq!(loaded.as_slice(), b"second");
}

#[test]
fn ssh_password_a_store_that_refuses_leaves_no_index_entry() {
    let r = Rig::new();
    r.store.fail_save.store(true, Ordering::SeqCst);

    assert!(r.save("thor-a", &root(), CANARY).is_err());

    assert!(r.indexed("thor-a").is_empty());
}

#[test]
fn ssh_password_an_index_that_cannot_be_written_takes_the_stored_password_back_out() {
    let r = Rig::new();
    // `devices.json` turned into a folder: the next write of it fails.
    let file = r.home.path().join("devices.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();

    assert!(r.save("thor-a", &root(), CANARY).is_err());

    assert!(
        !r.store.has(&root().credential_ref(&dev("thor-a"))),
        "rolled back"
    );
}

#[test]
fn ssh_password_an_unknown_device_saves_nothing() {
    let r = Rig::new();

    assert!(r.save("nobody", &root(), CANARY).is_err());

    assert!(r.store.values.lock().unwrap().is_empty());
}

#[test]
fn ssh_password_a_saved_password_is_on_no_file_in_serux_home() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();

    let files = files_under(r.home.path());

    assert!(
        files.iter().any(|(_, b)| contains(b, "10.0.0.5")),
        "control: the index is on disk"
    );
    for (path, bytes) in &files {
        assert!(
            !contains(bytes, CANARY),
            "the password is in {}",
            path.display()
        );
    }
}

// ---- when to offer ---------------------------------------------------------

#[test]
fn ssh_password_the_offer_needs_a_typed_password_the_setting_and_a_lasting_store() {
    let lasting = FakeStore::default();
    let temporary = FakeStore {
        temporary: true,
        ..FakeStore::default()
    };
    assert!(offer_wanted(true, true, &lasting));
    assert!(
        !offer_wanted(false, true, &lasting),
        "nothing typed: it was saved or not a password"
    );
    assert!(
        !offer_wanted(true, false, &lasting),
        "the person turned it off"
    );
    assert!(
        !offer_wanted(true, true, &temporary),
        "the store would forget it"
    );
}

// ---- using -----------------------------------------------------------------

#[test]
fn ssh_password_no_loader_is_made_for_a_target_that_was_never_saved() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();

    for (device, target) in [
        ("thor-b", root()),
        ("thor-a", SshTarget::new("admin", "10.0.0.5", 22)),
        ("thor-a", SshTarget::new("root", "10.0.0.6", 22)),
        ("thor-a", SshTarget::new("root", "10.0.0.5", 2222)),
    ] {
        assert!(
            saved_loader(&r.catalog, shared(&r), &dev(device), &target).is_none(),
            "{device} {target:?}"
        );
    }
}

/// The rig's store as the shared handle `saved_loader` keeps.
fn shared(r: &Rig) -> std::sync::Arc<dyn PasswordStore> {
    r.store.clone()
}

#[test]
fn ssh_password_the_loader_reads_the_saved_password_in_any_spelling_of_the_host() {
    let r = Rig::new();
    r.save("thor-a", &SshTarget::new("root", "thor.lab", 22), CANARY)
        .unwrap();

    let load = saved_loader(
        &r.catalog,
        shared(&r),
        &dev("thor-a"),
        &SshTarget::new("root", "THOR.LAB.", 22),
    )
    .expect("a loader");

    let secret = load().unwrap().expect("a value");
    assert_eq!(secret.as_slice(), CANARY.as_bytes());
    assert!(secret.is_secret());
}

#[test]
fn ssh_password_an_index_entry_with_nothing_in_the_store_reads_as_nothing_saved() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.values.lock().unwrap().clear();

    let load = saved_loader(&r.catalog, shared(&r), &dev("thor-a"), &root()).expect("a loader");

    assert!(load().unwrap().is_none(), "so the person is asked");
}

#[test]
fn ssh_password_a_store_that_cannot_be_read_is_an_error_not_nothing() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.fail_load.store(true, Ordering::SeqCst);

    let load = saved_loader(&r.catalog, shared(&r), &dev("thor-a"), &root()).expect("a loader");

    assert!(
        load().is_err(),
        "a locked store must not fall back to asking"
    );
}

// ---- listing and deleting ----------------------------------------------------

#[test]
fn ssh_password_the_list_names_targets_and_says_which_are_still_stored() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    let admin = SshTarget::new("admin", "10.0.0.5", 22);
    r.save("thor-a", &admin, "other").unwrap();
    r.store
        .values
        .lock()
        .unwrap()
        .remove(&admin.credential_ref(&dev("thor-a")).to_string());

    let list = list_passwords(&r.catalog, &*r.store, &dev("thor-a")).unwrap();

    assert_eq!(
        list,
        [SavedView::of(&root(), true), SavedView::of(&admin, false),]
    );
    let json = serde_json::to_string(&list).unwrap();
    assert!(!json.contains(CANARY), "{json}");
}

#[test]
fn ssh_password_a_list_the_store_cannot_answer_is_an_error() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.fail_load.store(true, Ordering::SeqCst);

    assert!(list_passwords(&r.catalog, &*r.store, &dev("thor-a")).is_err());
}

#[test]
fn ssh_password_deleting_clears_the_store_then_the_index() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();

    delete_password(&r.catalog, &*r.store, &dev("thor-a"), &root()).unwrap();

    assert!(!r.store.has(&root().credential_ref(&dev("thor-a"))));
    assert!(r.indexed("thor-a").is_empty());
}

#[test]
fn ssh_password_a_store_that_will_not_delete_leaves_the_index_as_it_was() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.fail_delete.store(true, Ordering::SeqCst);

    assert!(delete_password(&r.catalog, &*r.store, &dev("thor-a"), &root()).is_err());

    assert_eq!(r.indexed("thor-a"), [root()]);
}

#[test]
fn ssh_password_deleting_one_the_store_no_longer_has_still_clears_the_index() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.values.lock().unwrap().clear();

    delete_password(&r.catalog, &*r.store, &dev("thor-a"), &root()).unwrap();

    assert!(r.indexed("thor-a").is_empty());
}

#[test]
fn ssh_password_deleting_a_device_clears_all_of_its_passwords_and_only_its_own() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.save("thor-a", &SshTarget::new("admin", "h", 22), "x")
        .unwrap();
    r.save("thor-b", &root(), "y").unwrap();

    delete_device_passwords(&r.catalog, &*r.store, &dev("thor-a")).unwrap();

    assert!(!r.store.has(&root().credential_ref(&dev("thor-a"))));
    assert!(r.store.has(&root().credential_ref(&dev("thor-b"))));
}

#[test]
fn ssh_password_a_device_whose_passwords_cannot_be_deleted_is_reported() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.fail_delete.store(true, Ordering::SeqCst);

    assert!(delete_device_passwords(&r.catalog, &*r.store, &dev("thor-a")).is_err());
}

// ---- for the redaction of local terminal quotes (T105) ---------------------

#[test]
fn ssh_password_every_saved_password_of_every_device_is_read_for_redaction() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.save("thor-b", &SshTarget::new("admin", "h", 22), "second-pass")
        .unwrap();
    // An index entry whose value is gone is skipped, not an error.
    r.save("thor-b", &SshTarget::new("gone", "h", 22), "x")
        .unwrap();
    r.store.values.lock().unwrap().remove(
        &SshTarget::new("gone", "h", 22)
            .credential_ref(&dev("thor-b"))
            .to_string(),
    );

    let mut values: Vec<String> = all_saved_passwords(&r.catalog, &*r.store)
        .unwrap()
        .iter()
        .map(|v| v.as_str().to_owned())
        .collect();
    values.sort();

    assert_eq!(values, [CANARY.to_owned(), "second-pass".to_owned()]);
}

#[test]
fn ssh_password_a_store_that_cannot_be_read_for_redaction_is_an_error() {
    let r = Rig::new();
    r.save("thor-a", &root(), CANARY).unwrap();
    r.store.fail_load.store(true, Ordering::SeqCst);

    assert!(all_saved_passwords(&r.catalog, &*r.store).is_err());
}

#[test]
fn ssh_password_with_nothing_saved_the_store_is_not_touched() {
    let r = Rig::new();
    r.store.fail_load.store(true, Ordering::SeqCst);

    assert!(all_saved_passwords(&r.catalog, &*r.store)
        .unwrap()
        .is_empty());
}
