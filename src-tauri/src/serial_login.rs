//! Saved serial login passwords on the app side (T134, DESIGN.md 4.13.3, ADR-0051):
//! saving one after a login, listing and deleting them, and reading all of them for
//! the redaction of what leaves for a model.
//!
//! A password lives only in the credential store and in memory while it is used.
//! `devices.json` holds the index of users, never a password (RL-03). What goes to
//! the window is a user name and whether the store still has it (RL-15).

use serde::Serialize;
use serux_agent::Zeroizing;
use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use crate::catalog::CatalogState;
use crate::ssh_password::PasswordStore;

/// Save the password of `target` on `device`: the store first, then the index. An
/// index that cannot be written takes the stored password back out, so neither is
/// left without the other. The error text never holds the password.
pub fn save_login(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
    target: &LoginTarget,
    password: &[u8],
) -> Result<(), String> {
    // An unknown device gets nothing written anywhere.
    catalog.login_passwords_of(device).map_err(|e| e.message)?;
    let reference = target.credential_ref(device);
    store
        .save(&reference, &WriteBytes::secret(password.to_vec()))
        .map_err(|e| e.to_string())?;
    if let Err(e) = catalog.add_login_password(device, target) {
        let _ = store.delete(&reference);
        return Err(e.message);
    }
    Ok(())
}

/// One saved login as the device window lists it: the user, and whether the store
/// still has the password. Never the password.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoginView {
    pub user: String,
    pub stored: bool,
}

/// The saved logins of one device. A store that cannot answer is an error, not an
/// empty list.
pub fn list_logins(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
) -> Result<Vec<LoginView>, String> {
    let targets = catalog.login_passwords_of(device).map_err(|e| e.message)?;
    targets
        .iter()
        .map(|t| match store.load(&t.credential_ref(device)) {
            Ok(_) => Ok(LoginView {
                user: t.user.clone(),
                stored: true,
            }),
            Err(CredentialError::NotFound) => Ok(LoginView {
                user: t.user.clone(),
                stored: false,
            }),
            Err(other) => Err(other.to_string()),
        })
        .collect()
}

/// Delete one saved login: the store first, then the index. A store that will not
/// delete leaves the index as it was, so the entry can be tried again.
pub fn delete_login(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
    target: &LoginTarget,
) -> Result<(), String> {
    store
        .delete(&target.credential_ref(device))
        .map_err(|e| e.to_string())?;
    catalog
        .remove_login_password(device, target)
        .map_err(|e| e.message)
}

/// Delete every saved login of a device that is about to be deleted. One that
/// cannot be deleted is an error, and the device is then kept (ADR-0051 L6).
pub fn delete_device_logins(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
) -> Result<(), String> {
    for target in catalog.login_passwords_of(device).map_err(|e| e.message)? {
        store
            .delete(&target.credential_ref(device))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The credential references of the logins saved on one device, so the redactor of
/// that device's conversation finds a password the console happened to echo. An
/// unknown device, or none, has none.
pub fn device_login_refs(
    catalog: &CatalogState,
    device: &str,
) -> Vec<serux_store::meta::CredentialRef> {
    let Ok(id) = DeviceId::new(device) else {
        return Vec::new();
    };
    catalog
        .login_passwords_of(&id)
        .unwrap_or_default()
        .iter()
        .map(|t| t.credential_ref(&id))
        .collect()
}

/// Every saved login password of every device, for the redaction of what is sent to
/// a model. Only in memory, zeroed when dropped. A value that is gone is skipped; a
/// store that fails is an error, and the message is then not sent (RL-08).
pub fn all_saved_logins(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
) -> Result<Vec<Zeroizing<String>>, CredentialError> {
    let mut out = Vec::new();
    for (device, target) in catalog.all_login_passwords() {
        match store.load(&target.credential_ref(&device)) {
            Ok(secret) => out.push(Zeroizing::new(
                String::from_utf8_lossy(secret.as_slice()).into_owned(),
            )),
            Err(CredentialError::NotFound) => {}
            Err(other) => return Err(other),
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "serial_login_tests.rs"]
mod tests;
