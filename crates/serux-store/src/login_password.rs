//! Saved serial login passwords: where each lives in the credential store and the
//! index in the device profile (DESIGN.md 4.13.3, ADR-0051).
//!
//! The password itself is only in the system credential store. The device profile
//! keeps `{user}` for each one, because the store cannot list what it holds and the
//! device window needs the list. A serial port has no host or port, so the user name
//! is the whole key.

use serde::{Deserialize, Serialize};
use serux_types::ids::DeviceId;
use sha2::{Digest, Sha256};

use crate::meta::CredentialRef;

/// One user whose serial login password was saved. Holds no password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginTarget {
    pub user: String,
}

impl LoginTarget {
    pub fn new(user: &str) -> Self {
        Self {
            user: user.to_owned(),
        }
    }

    /// Where its password is in the credential store: `cred://<device>/login-<16
    /// hex>`. The suffix is the first 8 bytes of the SHA-256 of `login`, a zero
    /// byte and the user name as typed (user names are case sensitive), so two
    /// users never share one and the name needs no escaping.
    pub fn credential_ref(&self, device: &DeviceId) -> CredentialRef {
        let mut hasher = Sha256::new();
        hasher.update(b"login");
        hasher.update([0u8]);
        hasher.update(self.user.as_bytes());
        let digest = hasher.finalize();
        let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
        // A device id and `login-` plus 16 hex digits always parse: the id was
        // checked when it was made, and the name is a 22-character slug.
        CredentialRef::parse(&format!("cred://{device}/login-{hex}"))
            .unwrap_or_else(|_| unreachable!("a device id and a hex name form a valid reference"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str) -> DeviceId {
        DeviceId::new(id).expect("device id")
    }

    fn reference(user: &str) -> String {
        LoginTarget::new(user)
            .credential_ref(&device("thor-a"))
            .to_string()
    }

    #[test]
    fn login_password_the_reference_is_under_the_device_and_a_valid_slug() {
        let text = reference("root");
        let name = text
            .strip_prefix("cred://thor-a/login-")
            .expect("under the device");
        assert_eq!(name.len(), 16, "{text}");
        assert!(
            name.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "{text}"
        );
        assert_eq!(
            CredentialRef::parse(&text).expect("parses").to_string(),
            text
        );
    }

    #[test]
    fn login_password_the_suffix_is_stable_and_differs_by_user_and_by_case() {
        assert_eq!(reference("root"), reference("root"));
        assert_ne!(reference("root"), reference("admin"));
        assert_ne!(
            reference("root"),
            reference("Root"),
            "user names are case sensitive"
        );
        assert_ne!(
            reference("root"),
            reference("root "),
            "as typed, spaces included"
        );
    }

    #[test]
    fn login_password_the_suffix_is_the_sha256_prefix_of_login_zero_user() {
        // sha256("login\0root"), first 8 bytes, written down so a change shows.
        let mut hasher = Sha256::new();
        hasher.update(b"login\0root");
        let want: String = hasher
            .finalize()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(reference("root"), format!("cred://thor-a/login-{want}"));
    }

    #[test]
    fn login_password_the_reference_differs_from_an_ssh_one_of_the_same_user() {
        let ssh = crate::ssh_password::SshTarget::new("root", "10.0.0.5", 22)
            .credential_ref(&device("thor-a"))
            .to_string();
        assert!(ssh.contains("/ssh-"));
        assert!(!reference("root").contains("/ssh-"));
        assert_ne!(ssh, reference("root"));
    }

    #[test]
    fn login_password_the_reference_differs_per_device() {
        let a = LoginTarget::new("root")
            .credential_ref(&device("thor-a"))
            .to_string();
        let b = LoginTarget::new("root")
            .credential_ref(&device("thor-b"))
            .to_string();
        assert_ne!(a, b);
    }
}
