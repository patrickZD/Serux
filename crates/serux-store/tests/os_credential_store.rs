//! The real operating system credential store (T32, F-CRED-01).
//!
//! Ignored by default: it writes to the user's real credential store, so CI and
//! `cargo test --workspace` never touch it. Run it by hand on Windows or on a
//! Linux desktop with a Secret Service:
//!
//!   cargo test -p serux-store --test os_credential_store -- --ignored
//!
//! The entry uses a name no real device has and is removed at the end, even
//! when an assertion fails.

use std::sync::Arc;

use serux_store::credential::{CredentialError, CredentialVault, Durability};
use serux_store::meta::CredentialRef;
use serux_types::secret::WriteBytes;

fn os_vault() -> CredentialVault {
    #[cfg(windows)]
    let store = windows_native_keyring_store::Store::new().expect("Windows credential store");
    #[cfg(all(unix, not(target_os = "macos")))]
    let store =
        zbus_secret_service_keyring_store::Store::new().expect("Secret Service on the session bus");
    let store: Arc<keyring_core::CredentialStore> = store;
    CredentialVault::new(store)
}

/// Removes the entry when dropped, so a failed assertion leaves nothing behind.
struct Cleanup(CredentialVault, CredentialRef);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.0.delete(&self.1);
    }
}

#[test]
#[ignore = "writes to the real OS credential store; run by hand"]
fn the_os_store_keeps_a_credential_and_gives_it_back() {
    let vault = os_vault();
    let r = CredentialRef::parse("cred://serux-selftest/ssh-login").expect("reference");
    let _cleanup = Cleanup(vault.clone(), r.clone());
    let secret = vec![b'S', b'e', b'r', b'u', b'x', 0x00, 0xff, b'!'];

    assert_eq!(vault.durability(), Durability::Persistent);
    vault
        .save(&r, &WriteBytes::secret(secret.clone()))
        .expect("save");

    assert!(vault.exists(&r).expect("exists"));
    assert_eq!(vault.load(&r).expect("load").as_slice(), &secret[..]);

    vault.delete(&r).expect("delete");
    assert!(matches!(vault.load(&r), Err(CredentialError::NotFound)));
}
