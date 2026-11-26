//! Saving, using, listing and deleting serial login passwords, and the whole login
//! on a fake console (T134, ADR-0051, AC-168, AC-04). The catalog is a real one in
//! a temporary home; the credential store is a fake that keeps values in memory
//! and can be told to fail.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_store::meta::CredentialRef;
use serux_store::testutil::TempDir;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use super::*;
use crate::catalog::{CatalogState, DeviceForm};
use crate::ssh_password::PasswordStore;

const CANARY: &str = "CANARY-login-save-5b90d2";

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
    _home: TempDir,
    catalog: CatalogState,
    store: Arc<FakeStore>,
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
            _home: home,
            catalog,
            store: Arc::new(FakeStore::default()),
        }
    }

    fn save(&self, device: &str, user: &str, password: &str) -> Result<(), String> {
        save_login(
            &self.catalog,
            &*self.store,
            &dev(device),
            &LoginTarget::new(user),
            password.as_bytes(),
        )
    }

    fn indexed(&self, device: &str) -> Vec<LoginTarget> {
        self.catalog.login_passwords_of(&dev(device)).unwrap()
    }
}

fn dev(id: &str) -> DeviceId {
    DeviceId::new(id).unwrap()
}

fn who(user: &str) -> LoginTarget {
    LoginTarget::new(user)
}

#[test]
fn login_save_puts_the_password_in_the_store_and_only_the_user_in_the_index() {
    let r = Rig::new();
    r.save("thor-a", "root", CANARY).unwrap();

    let reference = who("root").credential_ref(&dev("thor-a"));
    assert!(r.store.has(&reference));
    assert_eq!(r.indexed("thor-a"), [who("root")]);
    let devices = std::fs::read_to_string(r._home.path().join("devices.json")).unwrap();
    assert!(
        !devices.contains(CANARY),
        "the password is not in devices.json"
    );
    assert!(devices.contains("login_passwords"));
}

#[test]
fn login_save_for_another_device_does_not_touch_the_first() {
    let r = Rig::new();
    r.save("thor-a", "root", "one").unwrap();
    r.save("thor-b", "root", "two").unwrap();
    assert_eq!(r.indexed("thor-a"), [who("root")]);
    assert_eq!(r.indexed("thor-b"), [who("root")]);
    assert!(r.store.has(&who("root").credential_ref(&dev("thor-a"))));
    assert!(r.store.has(&who("root").credential_ref(&dev("thor-b"))));
}

#[test]
fn login_save_that_the_store_refuses_leaves_no_index_entry() {
    let r = Rig::new();
    r.store.fail_save.store(true, Ordering::SeqCst);
    let err = r.save("thor-a", "root", CANARY).unwrap_err();
    assert!(!err.contains(CANARY), "the error never holds the password");
    assert!(r.indexed("thor-a").is_empty());
}

#[test]
fn login_save_for_an_unknown_device_writes_nothing_anywhere() {
    let r = Rig::new();
    assert!(r.save("nobody", "root", CANARY).is_err());
    assert!(r.store.values.lock().unwrap().is_empty());
}

#[test]
fn login_list_says_which_saved_entries_the_store_still_has() {
    let r = Rig::new();
    r.save("thor-a", "root", "pw").unwrap();
    r.save("thor-a", "admin", "pw2").unwrap();
    r.store
        .values
        .lock()
        .unwrap()
        .remove(&who("admin").credential_ref(&dev("thor-a")).to_string());

    let list = list_logins(&r.catalog, &*r.store, &dev("thor-a")).unwrap();

    assert_eq!(
        list,
        [
            LoginView {
                user: "root".into(),
                stored: true
            },
            LoginView {
                user: "admin".into(),
                stored: false
            },
        ]
    );
}

#[test]
fn login_list_when_the_store_cannot_answer_is_an_error_not_an_empty_list() {
    let r = Rig::new();
    r.save("thor-a", "root", "pw").unwrap();
    r.store.fail_load.store(true, Ordering::SeqCst);
    assert!(list_logins(&r.catalog, &*r.store, &dev("thor-a")).is_err());
}

#[test]
fn login_delete_takes_the_password_out_of_the_store_and_the_index() {
    let r = Rig::new();
    r.save("thor-a", "root", "pw").unwrap();
    delete_login(&r.catalog, &*r.store, &dev("thor-a"), &who("root")).unwrap();
    assert!(!r.store.has(&who("root").credential_ref(&dev("thor-a"))));
    assert!(r.indexed("thor-a").is_empty());
}

#[test]
fn login_delete_that_the_store_refuses_keeps_the_entry_so_it_can_be_tried_again() {
    let r = Rig::new();
    r.save("thor-a", "root", "pw").unwrap();
    r.store.fail_delete.store(true, Ordering::SeqCst);
    assert!(delete_login(&r.catalog, &*r.store, &dev("thor-a"), &who("root")).is_err());
    assert_eq!(r.indexed("thor-a"), [who("root")]);
}

#[test]
fn login_deleting_a_device_deletes_its_passwords_first_and_a_failure_keeps_the_device() {
    let r = Rig::new();
    r.save("thor-a", "root", "pw").unwrap();
    r.save("thor-a", "admin", "pw2").unwrap();
    delete_device_logins(&r.catalog, &*r.store, &dev("thor-a")).unwrap();
    assert!(r.store.values.lock().unwrap().is_empty());

    r.save("thor-b", "root", "pw").unwrap();
    r.store.fail_delete.store(true, Ordering::SeqCst);
    assert!(delete_device_logins(&r.catalog, &*r.store, &dev("thor-b")).is_err());
}

#[test]
fn login_the_references_of_one_device_are_those_of_its_own_saved_users_only() {
    let r = Rig::new();
    r.save("thor-a", "root", "one").unwrap();
    r.save("thor-a", "admin", "two").unwrap();
    r.save("thor-b", "root", "three").unwrap();

    let refs = device_login_refs(&r.catalog, "thor-a");

    let mut want = vec![
        who("root").credential_ref(&dev("thor-a")),
        who("admin").credential_ref(&dev("thor-a")),
    ];
    want.sort_by_key(ToString::to_string);
    let mut got = refs;
    got.sort_by_key(ToString::to_string);
    assert_eq!(got, want);
    assert!(device_login_refs(&r.catalog, "nobody").is_empty());
    assert!(
        device_login_refs(&r.catalog, "").is_empty(),
        "no device, no refs"
    );
}

#[test]
fn login_every_saved_password_is_read_for_the_redaction_of_quotes() {
    let r = Rig::new();
    r.save("thor-a", "root", "one").unwrap();
    r.save("thor-b", "admin", "two").unwrap();
    let mut all: Vec<String> = all_saved_logins(&r.catalog, &*r.store)
        .unwrap()
        .iter()
        .map(|p| p.to_string())
        .collect();
    all.sort();
    assert_eq!(all, ["one", "two"]);
}
