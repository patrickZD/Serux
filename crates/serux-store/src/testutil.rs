//! Test helpers. A throwaway directory under the OS temp dir, removed on drop,
//! so tests never touch the real `~/.serux`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use keyring_core::api::{CredentialPersistence, CredentialStoreApi};
use keyring_core::{mock, CredentialStore, Entry};

use crate::credential::CredentialVault;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct TempDir(PathBuf);

impl Default for TempDir {
    fn default() -> Self {
        Self::new()
    }
}

impl TempDir {
    pub fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("serux-test-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The crate's mock store always reports process-only persistence, so it
/// cannot stand in for a store that keeps credentials. This wrapper forwards
/// everything to the mock and lets a test choose what it reports.
struct TestStore {
    inner: Arc<mock::Store>,
    persistence: fn() -> CredentialPersistence,
}

impl CredentialStoreApi for TestStore {
    fn vendor(&self) -> String {
        "Serux test store".to_owned()
    }
    fn id(&self) -> String {
        self.inner.id()
    }
    fn build(
        &self,
        service: &str,
        user: &str,
        modifiers: Option<&HashMap<&str, &str>>,
    ) -> keyring_core::Result<Entry> {
        self.inner.build(service, user, modifiers)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn persistence(&self) -> CredentialPersistence {
        (self.persistence)()
    }
}

pub fn vault_reporting(persistence: fn() -> CredentialPersistence) -> CredentialVault {
    let inner = mock::Store::new().expect("mock store");
    let store: Arc<CredentialStore> = Arc::new(TestStore { inner, persistence });
    CredentialVault::new(store)
}

/// A store that keeps credentials until they are deleted, like the real ones.
pub fn mock_vault() -> CredentialVault {
    vault_reporting(|| CredentialPersistence::UntilDelete)
}

/// A store that forgets at the end of the process.
pub fn temporary_vault() -> CredentialVault {
    vault_reporting(|| CredentialPersistence::ProcessOnly)
}
