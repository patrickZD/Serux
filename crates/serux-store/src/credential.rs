//! Credential store (F-CRED-01, F-CRED-03, ADR-0010, T32).
//!
//! SSH passwords and private key passphrases live in the operating system's
//! credential store (Windows Credential Manager, Linux Secret Service). A
//! `cred://<device_id>/<name>` reference names one; `meta.json` and the audit
//! log hold only the reference, never the value (RL-03).
//!
//! The store behind this type is injected, so tests use an in-memory one and
//! never touch the real credential store, and so no test depends on a
//! process-wide default.
//!
//! When the platform store cannot keep a credential across restarts (no Secret
//! Service on a Linux desktop, say), `save` refuses and returns
//! `CredentialError::NotPersistent`. Serux then asks for the value each time it
//! is needed. It does not fall back to a file: there is no plaintext storage.

use std::fmt;
use std::sync::Arc;

use keyring_core::api::CredentialPersistence;
use keyring_core::{CredentialStore, Entry};
use serux_types::secret::WriteBytes;
use zeroize::Zeroizing;

use crate::meta::CredentialRef;

/// The service name every Serux credential is filed under, so they are easy to
/// find and to remove from the system's own credential manager.
const SERVICE: &str = "Serux";

#[derive(Debug)]
pub enum CredentialError {
    /// The platform store keeps credentials only for this process or this
    /// login, or is not there at all. Nothing was written.
    NotPersistent,
    /// No credential is stored under that reference.
    NotFound,
    /// The store exists but cannot be used now: locked, denied, or failing.
    /// The text is the platform's and never contains the credential.
    Unavailable(String),
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CredentialError::NotPersistent => {
                write!(f, "the system credential store cannot keep this credential")
            }
            CredentialError::NotFound => write!(f, "no credential is stored for this reference"),
            CredentialError::Unavailable(why) => {
                write!(f, "the system credential store is unavailable: {why}")
            }
        }
    }
}

impl std::error::Error for CredentialError {}

/// Whether a credential written now would still be there after a restart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// Kept until deleted.
    Persistent,
    /// Lost when the process ends, the user logs out, or the machine restarts.
    Temporary,
}

#[derive(Clone)]
pub struct CredentialVault {
    store: Arc<CredentialStore>,
}

// Nothing here is worth printing, and a derived `Debug` could reach a backend
// that holds secrets.
impl fmt::Debug for CredentialVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CredentialVault")
    }
}

impl CredentialVault {
    pub fn new(store: Arc<CredentialStore>) -> Self {
        Self { store }
    }

    /// The vault on the platform's own credential store: Credential Manager on
    /// Windows, Secret Service on Linux (DESIGN.md 4.12). Fails when that store
    /// cannot be reached, for example no Secret Service on the session bus.
    pub fn os() -> Result<Self, CredentialError> {
        #[cfg(windows)]
        let store = windows_native_keyring_store::Store::new().map_err(unavailable)?;
        #[cfg(all(unix, not(target_os = "macos")))]
        let store = zbus_secret_service_keyring_store::Store::new().map_err(unavailable)?;
        #[cfg(any(windows, all(unix, not(target_os = "macos"))))]
        {
            let store: Arc<CredentialStore> = store;
            Ok(Self::new(store))
        }
        #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
        Err(CredentialError::Unavailable(
            "this platform has no supported credential store".to_owned(),
        ))
    }

    pub fn durability(&self) -> Durability {
        match self.store.persistence() {
            CredentialPersistence::UntilDelete => Durability::Persistent,
            _ => Durability::Temporary,
        }
    }

    /// Store `secret` under `reference`, replacing any earlier value.
    pub fn save(
        &self,
        reference: &CredentialRef,
        secret: &WriteBytes,
    ) -> Result<(), CredentialError> {
        if self.durability() == Durability::Temporary {
            return Err(CredentialError::NotPersistent);
        }
        self.entry(reference)?
            .set_secret(secret.as_slice())
            .map_err(unavailable)
    }

    /// The stored value, ready to send. It is cleared from memory when dropped.
    pub fn load(&self, reference: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        let bytes = self.entry(reference)?.get_secret().map_err(|e| match e {
            keyring_core::Error::NoEntry => CredentialError::NotFound,
            other => unavailable(other),
        })?;
        Ok(WriteBytes::Secret(Zeroizing::new(bytes)))
    }

    pub fn exists(&self, reference: &CredentialRef) -> Result<bool, CredentialError> {
        match self.load(reference) {
            Ok(_) => Ok(true),
            Err(CredentialError::NotFound) => Ok(false),
            Err(other) => Err(other),
        }
    }

    /// Remove a credential. Removing one that is not there is not an error.
    pub fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError> {
        match self.entry(reference)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(other) => Err(unavailable(other)),
        }
    }

    fn entry(&self, reference: &CredentialRef) -> Result<Entry, CredentialError> {
        self.store
            .build(SERVICE, &reference.to_string(), None)
            .map_err(unavailable)
    }
}

/// Keep the platform's description of the failure and nothing else: the error
/// types of the backends do not carry the secret.
fn unavailable(e: keyring_core::Error) -> CredentialError {
    CredentialError::Unavailable(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{mock_vault, temporary_vault};

    const CANARY: &[u8] = b"CANARY-ssh-passw0rd-4f81";

    fn reference(text: &str) -> CredentialRef {
        CredentialRef::parse(text).expect("a valid reference")
    }

    #[test]
    fn a_saved_credential_loads_back_byte_for_byte() {
        let vault = mock_vault();
        let r = reference("cred://thor-a/ssh-login");

        vault
            .save(&r, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();

        let loaded = vault.load(&r).unwrap();
        assert!(loaded.is_secret());
        assert_eq!(loaded.as_slice(), CANARY);
    }

    #[test]
    fn non_utf8_and_empty_secrets_survive() {
        let vault = mock_vault();
        let bytes = vec![0x00, 0xff, 0xfe, 0x80, b'a'];

        vault
            .save(
                &reference("cred://thor-a/key-pass"),
                &WriteBytes::secret(bytes.clone()),
            )
            .unwrap();
        vault
            .save(
                &reference("cred://thor-a/empty"),
                &WriteBytes::secret(Vec::new()),
            )
            .unwrap();

        assert_eq!(
            vault
                .load(&reference("cred://thor-a/key-pass"))
                .unwrap()
                .as_slice(),
            &bytes[..]
        );
        assert_eq!(
            vault
                .load(&reference("cred://thor-a/empty"))
                .unwrap()
                .as_slice(),
            b""
        );
    }

    #[test]
    fn saving_again_replaces_the_old_value() {
        let vault = mock_vault();
        let r = reference("cred://thor-a/ssh-login");

        vault
            .save(&r, &WriteBytes::secret(b"first".to_vec()))
            .unwrap();
        vault
            .save(&r, &WriteBytes::secret(b"second".to_vec()))
            .unwrap();

        assert_eq!(vault.load(&r).unwrap().as_slice(), b"second");
    }

    #[test]
    fn two_references_do_not_share_a_value() {
        let vault = mock_vault();
        let a = reference("cred://thor-a/ssh-login");
        let b = reference("cred://thor-b/ssh-login");

        vault
            .save(&a, &WriteBytes::secret(b"for-a".to_vec()))
            .unwrap();
        vault
            .save(&b, &WriteBytes::secret(b"for-b".to_vec()))
            .unwrap();

        assert_eq!(vault.load(&a).unwrap().as_slice(), b"for-a");
        assert_eq!(vault.load(&b).unwrap().as_slice(), b"for-b");
    }

    #[test]
    fn a_missing_credential_is_not_found_and_not_an_error_for_exists() {
        let vault = mock_vault();
        let r = reference("cred://thor-a/never-saved");

        assert!(matches!(vault.load(&r), Err(CredentialError::NotFound)));
        assert!(!vault.exists(&r).unwrap());
    }

    #[test]
    fn delete_removes_the_value_and_deleting_twice_is_fine() {
        let vault = mock_vault();
        let r = reference("cred://thor-a/ssh-login");
        vault
            .save(&r, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();

        vault.delete(&r).unwrap();
        vault.delete(&r).unwrap();

        assert!(matches!(vault.load(&r), Err(CredentialError::NotFound)));
    }

    #[test]
    fn a_store_that_cannot_persist_is_refused_and_nothing_is_written() {
        // Process-only persistence is what a Linux desktop with no Secret
        // Service gives, for example.
        let vault = temporary_vault();
        assert_eq!(vault.durability(), Durability::Temporary);
        let r = reference("cred://thor-a/ssh-login");

        let result = vault.save(&r, &WriteBytes::secret(CANARY.to_vec()));

        assert!(matches!(result, Err(CredentialError::NotPersistent)));
        assert!(
            matches!(vault.load(&r), Err(CredentialError::NotFound)),
            "a refused save must leave nothing behind"
        );
    }

    /// T32 verify: a password goes into the vault, comes back out and is sent
    /// on a connection. Nothing the user could copy or export (the session
    /// directory, the device and tag files) may contain it in any common form.
    #[test]
    fn a_credential_used_for_a_login_leaves_no_trace_in_any_file() {
        use crate::frame_writer::FrameWriter;
        use crate::testutil::TempDir;
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine as _;
        use serux_types::frame::Direction;
        use time::OffsetDateTime;

        let dir = TempDir::new();
        let vault = mock_vault();
        let r = reference("cred://thor-a/ssh-login");
        let secret = String::from_utf8(CANARY.to_vec()).unwrap();
        vault
            .save(&r, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();

        // The login: fetch from the vault and write to the connection log.
        let mut frames = FrameWriter::open(&dir.path().join("conn-ssh-thor-a.jsonl")).unwrap();
        let loaded = vault.load(&r).unwrap();
        frames
            .write_bytes(Direction::Tx, OffsetDateTime::UNIX_EPOCH, &loaded)
            .unwrap();
        // What the application keeps next to it: only the reference.
        std::fs::write(
            dir.path().join("meta.json"),
            format!(r#"{{"credential_ref":"{r}"}}"#),
        )
        .unwrap();

        let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
        let needles = [secret.clone(), STANDARD.encode(&secret), hex];
        let mut searched = 0;
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            searched += 1;
            for needle in &needles {
                assert!(!text.contains(needle.as_str()), "found {needle} in a file");
            }
        }
        assert_eq!(searched, 2, "the log and the meta file were both searched");
    }

    #[test]
    fn errors_and_debug_output_never_contain_the_credential() {
        let vault = temporary_vault();
        let r = reference("cred://thor-a/ssh-login");
        let refused = vault
            .save(&r, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap_err();

        for text in [
            format!("{refused}"),
            format!("{refused:?}"),
            format!("{vault:?}"),
            format!("{:?}", vault.load(&r).unwrap_err()),
        ] {
            assert!(!text.contains("CANARY"), "{text}");
            assert!(!text.contains("passw0rd"), "{text}");
        }
    }

    #[test]
    fn an_endpoint_key_reference_parses_and_prints_back_unchanged() {
        let r = reference("cred://endpoint/vllm-lab");
        assert_eq!(r.to_string(), "cred://endpoint/vllm-lab");
        assert_eq!(r.endpoint_id().map(|e| e.as_str()), Some("vllm-lab"));
        assert!(reference("cred://thor-a/ssh-login").endpoint_id().is_none());
    }

    #[test]
    fn malformed_endpoint_references_are_refused() {
        for bad in [
            "cred://endpoint",
            "cred://endpoint/",
            "cred://endpoint/endpoint",
            "cred://endpoint/a/b",
            "cred://endpoint/Upper",
            "cred://endpoint/a b",
        ] {
            assert!(CredentialRef::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn building_an_endpoint_reference_from_an_id_matches_parsing_its_text() {
        let id = serux_types::ids::EndpointId::new("main").expect("id");
        assert_eq!(
            CredentialRef::endpoint(&id),
            reference("cred://endpoint/main")
        );
    }

    #[test]
    fn a_search_key_reference_parses_prints_back_and_is_not_an_endpoint() {
        let r = reference("cred://search/brave-main");
        assert_eq!(r.to_string(), "cred://search/brave-main");
        assert_eq!(r.search_id().map(|s| s.as_str()), Some("brave-main"));
        assert!(r.endpoint_id().is_none());
        assert!(reference("cred://endpoint/main").search_id().is_none());
        assert!(reference("cred://thor-a/ssh-login").search_id().is_none());
        let id = serux_types::ids::SearchId::new("brave-main").expect("id");
        assert_eq!(CredentialRef::search(&id), r);
    }

    #[test]
    fn malformed_search_references_are_refused() {
        for bad in [
            "cred://search",
            "cred://search/",
            "cred://search/search",
            "cred://search/a/b",
            "cred://search/Upper",
            "cred://search/a b",
        ] {
            assert!(CredentialRef::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_search_key_is_stored_apart_from_an_endpoint_key_of_the_same_name() {
        let vault = mock_vault();
        let search = reference("cred://search/main");
        let endpoint = reference("cred://endpoint/main");
        vault
            .save(&search, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();
        assert!(vault.exists(&search).unwrap());
        assert!(!vault.exists(&endpoint).unwrap());
    }

    #[test]
    fn an_endpoint_key_is_stored_apart_from_a_device_credential_of_the_same_name() {
        let vault = mock_vault();
        let key = reference("cred://endpoint/main");
        let device = reference("cred://main/endpoint-key");
        vault
            .save(&key, &WriteBytes::secret(CANARY.to_vec()))
            .unwrap();
        assert!(vault.exists(&key).unwrap());
        assert!(!vault.exists(&device).unwrap());
        vault.delete(&key).unwrap();
        assert!(!vault.exists(&key).unwrap());
    }
}
