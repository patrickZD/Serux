//! Saved SSH passwords: where each lives in the credential store, and the
//! index in the device profile (DESIGN.md 4.12, ADR-0050).
//!
//! The password itself is only in the system credential store. The device
//! profile keeps `{user, host, port}` for each one, because the store cannot
//! list what it holds and the device window and the redaction of local
//! terminal quotes both need the list.

use serde::{Deserialize, Serialize};
use serux_types::ids::DeviceId;
use sha2::{Digest, Sha256};

use crate::meta::CredentialRef;

/// One `user@host:port` whose password was saved. Holds no password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshTarget {
    pub user: String,
    pub host: String,
    pub port: u16,
}

impl SshTarget {
    pub fn new(user: &str, host: &str, port: u16) -> Self {
        Self {
            user: user.to_owned(),
            host: host.to_owned(),
            port,
        }
    }

    /// The same target in the form it is stored and compared in: the host
    /// without surrounding spaces or a trailing dot, in lower case. The user is
    /// kept as typed, because user names are case sensitive.
    pub fn normalized(&self) -> Self {
        Self {
            user: self.user.clone(),
            host: self.host.trim().trim_end_matches('.').to_lowercase(),
            port: self.port,
        }
    }

    /// Where its password is in the credential store:
    /// `cred://<device>/ssh-<16 hex>`. The suffix is the first 8 bytes of the
    /// SHA-256 of `ssh`, user, host and port with a zero byte between each, so
    /// no two targets share one and no field can run into the next. A hash,
    /// because a host name or an IPv6 address does not fit the 32-character
    /// slug the name must be.
    pub fn credential_ref(&self, device: &DeviceId) -> CredentialRef {
        let t = self.normalized();
        let mut hasher = Sha256::new();
        for part in [b"ssh".as_slice(), t.user.as_bytes(), t.host.as_bytes()] {
            hasher.update(part);
            hasher.update([0u8]);
        }
        hasher.update(t.port.to_be_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        // A device id and `ssh-` plus 16 hex digits always parse: the id was
        // checked when it was made, and the name is a 20-character slug.
        CredentialRef::parse(&format!("cred://{device}/ssh-{hex}"))
            .unwrap_or_else(|_| unreachable!("a device id and a hex name form a valid reference"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> DeviceId {
        DeviceId::new(id).expect("device id")
    }

    fn reference(user: &str, host: &str, port: u16) -> String {
        SshTarget::new(user, host, port)
            .credential_ref(&device("thor-a"))
            .to_string()
    }

    #[test]
    fn ssh_password_the_reference_is_under_the_device_and_a_valid_slug() {
        let text = reference("root", "192.168.1.10", 22);
        let name = text
            .strip_prefix("cred://thor-a/ssh-")
            .expect("under the device");
        assert_eq!(name.len(), 16, "{text}");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "{text}"
        );
        // It parses back, so the store and the meta file accept it.
        assert_eq!(
            CredentialRef::parse(&text).expect("parses").to_string(),
            text
        );
    }

    #[test]
    fn ssh_password_the_reference_is_the_same_every_time() {
        assert_eq!(
            reference("root", "10.0.0.5", 22),
            reference("root", "10.0.0.5", 22)
        );
    }

    #[test]
    fn ssh_password_host_case_spaces_and_a_trailing_dot_do_not_matter() {
        let plain = reference("root", "thor.lab", 22);
        for same in ["THOR.LAB", " thor.lab ", "thor.lab.", "Thor.Lab."] {
            assert_eq!(reference("root", same, 22), plain, "{same:?}");
        }
    }

    #[test]
    fn ssh_password_user_case_port_host_and_device_each_matter() {
        let base = reference("root", "10.0.0.5", 22);
        assert_ne!(
            reference("Root", "10.0.0.5", 22),
            base,
            "a user name is case sensitive"
        );
        assert_ne!(reference("root", "10.0.0.6", 22), base);
        assert_ne!(reference("root", "10.0.0.5", 2222), base);
        let other = SshTarget::new("root", "10.0.0.5", 22).credential_ref(&device("thor-b"));
        assert_ne!(other.to_string(), base);
    }

    #[test]
    fn ssh_password_fields_cannot_run_into_each_other() {
        // Without a separator "ab" + "c" and "a" + "bc" would be one target.
        assert_ne!(reference("ab", "c", 22), reference("a", "bc", 22));
    }

    #[test]
    fn ssh_password_an_ipv6_host_works() {
        let text = reference("root", "fe80::1", 22);
        assert!(CredentialRef::parse(&text).is_ok(), "{text}");
    }

    #[test]
    fn ssh_password_normalized_keeps_the_user_and_cleans_the_host() {
        let n = SshTarget::new("Admin", " Thor.Lab. ", 22).normalized();
        assert_eq!(n, SshTarget::new("Admin", "thor.lab", 22));
    }

    #[test]
    fn ssh_password_the_index_entry_holds_three_fields_and_no_password() {
        let json = serde_json::to_value(SshTarget::new("root", "10.0.0.5", 22)).expect("json");
        let mut keys: Vec<_> = json.as_object().expect("object").keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["host", "port", "user"]);
    }
}
