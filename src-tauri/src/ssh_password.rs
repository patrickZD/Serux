//! Saved SSH passwords on the app side (T110, DESIGN.md 4.14.2, ADR-0050):
//! saving one after a successful login, reading it back for the next one,
//! listing and deleting them, and reading all of them for the redaction of
//! local terminal quotes.
//!
//! A password lives only in the credential store and in memory while it is
//! used. `devices.json` holds the index of targets, never a password (RL-03).
//! What goes to the window is a target and whether it is still stored (RL-15).

use std::sync::Arc;

use serde::Serialize;
use serux_agent::Zeroizing;
use serux_store::credential::{CredentialError, CredentialVault, Durability};
use serux_store::meta::CredentialRef;
use serux_store::ssh_password::SshTarget;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use crate::catalog::CatalogState;
use crate::ssh_session::SavedLoader;

/// The part of the credential store this module uses. The real one is
/// `CredentialVault`; tests put in one that can be told to fail.
pub trait PasswordStore: Send + Sync {
    /// False for a store that forgets at the end of the process or the login.
    fn persistent(&self) -> bool;
    fn save(&self, reference: &CredentialRef, secret: &WriteBytes) -> Result<(), CredentialError>;
    fn load(&self, reference: &CredentialRef) -> Result<WriteBytes, CredentialError>;
    /// Deleting one that is not there is not an error.
    fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError>;
}

impl PasswordStore for CredentialVault {
    fn persistent(&self) -> bool {
        self.durability() == Durability::Persistent
    }
    fn save(&self, reference: &CredentialRef, secret: &WriteBytes) -> Result<(), CredentialError> {
        CredentialVault::save(self, reference, secret)
    }
    fn load(&self, reference: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        CredentialVault::load(self, reference)
    }
    fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError> {
        CredentialVault::delete(self, reference)
    }
}

/// Whether to ask after a login (DESIGN.md 4.14.2): only when the password was
/// typed this time, the person has not turned the offer off, and the store
/// keeps what it is given.
pub fn offer_wanted(typed: bool, setting: bool, store: &dyn PasswordStore) -> bool {
    typed && setting && store.persistent()
}

/// Save the password for `target` on `device`: the store first, then the
/// index. An index that cannot be written takes the stored password back out,
/// so neither is left without the other. The error text never holds the
/// password.
pub fn save_password(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
    target: &SshTarget,
    password: &[u8],
) -> Result<(), String> {
    // An unknown device gets nothing written anywhere.
    catalog.ssh_passwords_of(device).map_err(|e| e.message)?;
    let target = target.normalized();
    let reference = target.credential_ref(device);
    store
        .save(&reference, &WriteBytes::secret(password.to_vec()))
        .map_err(|e| e.to_string())?;
    if let Err(e) = catalog.add_ssh_password(device, &target) {
        let _ = store.delete(&reference);
        return Err(e.message);
    }
    Ok(())
}

/// A loader for the saved password of `target`, or `None` when none was saved
/// on this device, so the person is asked. A stored value that is gone reads
/// as nothing saved; a store that fails is an error, which stops the
/// connection instead of asking (DESIGN.md 4.14.2).
pub fn saved_loader(
    catalog: &CatalogState,
    store: Arc<dyn PasswordStore>,
    device: &DeviceId,
    target: &SshTarget,
) -> Option<SavedLoader> {
    if !catalog.has_ssh_password(device, target) {
        return None;
    }
    let reference = target.credential_ref(device);
    Some(Box::new(move || match store.load(&reference) {
        Ok(secret) => Ok(Some(secret)),
        Err(CredentialError::NotFound) => Ok(None),
        Err(other) => Err(other.to_string()),
    }))
}

/// One saved password as the device window lists it: the target, and whether
/// the store still has it. Never the password.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedView {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub stored: bool,
}

impl SavedView {
    pub fn of(target: &SshTarget, stored: bool) -> Self {
        Self {
            user: target.user.clone(),
            host: target.host.clone(),
            port: target.port,
            stored,
        }
    }
}

/// The saved passwords of one device. A store that cannot answer is an error.
pub fn list_passwords(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
) -> Result<Vec<SavedView>, String> {
    let targets = catalog.ssh_passwords_of(device).map_err(|e| e.message)?;
    targets
        .iter()
        .map(|t| match store.load(&t.credential_ref(device)) {
            Ok(_) => Ok(SavedView::of(t, true)),
            Err(CredentialError::NotFound) => Ok(SavedView::of(t, false)),
            Err(other) => Err(other.to_string()),
        })
        .collect()
}

/// Delete one saved password: the store first, then the index. A store that
/// will not delete leaves the index as it was, so the entry can be tried again.
pub fn delete_password(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
    target: &SshTarget,
) -> Result<(), String> {
    store
        .delete(&target.credential_ref(device))
        .map_err(|e| e.to_string())?;
    catalog
        .remove_ssh_password(device, target)
        .map_err(|e| e.message)
}

/// Delete every saved password of a device that is about to be deleted. One
/// that cannot be deleted is an error, and the device is then kept.
pub fn delete_device_passwords(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
    device: &DeviceId,
) -> Result<(), String> {
    for target in catalog.ssh_passwords_of(device).map_err(|e| e.message)? {
        store
            .delete(&target.credential_ref(device))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Every saved password of every device, for the redaction of a local
/// terminal quote (ADR-0049 Q1, ADR-0050 S8). Only in memory, zeroed when
/// dropped. A value that is gone is skipped; a store that fails is an error,
/// and the message is then not sent (RL-08).
pub fn all_saved_passwords(
    catalog: &CatalogState,
    store: &dyn PasswordStore,
) -> Result<Vec<Zeroizing<String>>, CredentialError> {
    let mut out = Vec::new();
    for (device, target) in catalog.all_ssh_passwords() {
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

// ---- glue for the running app ------------------------------------------------

/// The system credential store, or `None` where the platform has none. Then no
/// password is read or offered, and every login asks.
pub fn system_store() -> Option<Arc<dyn PasswordStore>> {
    CredentialVault::os()
        .ok()
        .map(|v| Arc::new(v) as Arc<dyn PasswordStore>)
}

/// `ssh.offer_save_password` now. A home or a settings file that cannot be read
/// means no offer: saving is something the person opts into, not a fallback.
fn offer_setting() -> bool {
    serux_store::home::serux_home()
        .ok()
        .and_then(|home| serux_store::config::load(&home).ok())
        .is_some_and(|loaded| loaded.config.ssh.offer_save_password)
}

/// What an SSH open or reconnect needs to use a saved password: the store and
/// a loader, or nothing when the method is not "password", the device id is
/// not valid, or the platform has no store.
pub struct ForLogin {
    pub store: Option<Arc<dyn PasswordStore>>,
    pub loader: Option<SavedLoader>,
    pub device: Option<DeviceId>,
    pub target: SshTarget,
}

pub fn for_login(
    catalog: &CatalogState,
    device_id: &str,
    is_password: bool,
    target: SshTarget,
) -> ForLogin {
    let device = DeviceId::new(device_id).ok();
    let store = if is_password { system_store() } else { None };
    let loader = match (&store, &device) {
        (Some(store), Some(device)) => saved_loader(catalog, Arc::clone(store), device, &target),
        _ => None,
    };
    ForLogin {
        store,
        loader,
        device,
        target,
    }
}

/// After a login with a typed password, ask whether to save it (DESIGN.md
/// 4.14.2). The connection does not wait. The password copy moves into the
/// answer's action and is zeroed when the action runs or is dropped.
pub fn offer_after_login(
    app: &tauri::AppHandle,
    prompts: &crate::ssh_prompt::Prompts,
    connection: &str,
    login: ForLogin,
    typed: Option<Zeroizing<Vec<u8>>>,
) {
    let (Some(password), Some(store), Some(device)) = (typed, login.store, login.device) else {
        return;
    };
    if !offer_wanted(true, offer_setting(), &*store) {
        return;
    }
    let target = login.target;
    let handle = app.clone();
    let (user, host, port) = (target.user.clone(), target.host.clone(), target.port);
    let action: crate::ssh_prompt::SaveAction = Box::new(move |yes| {
        if !yes {
            return Ok(());
        }
        use tauri::Manager;
        let catalog = handle.state::<CatalogState>();
        save_password(&catalog, &*store, &device, &target, &password)
    });
    let event = prompts.offer_save_password(connection, &user, &host, port, action);
    use tauri::Emitter;
    // Best effort: a window that is gone cannot answer, and the offer is
    // dropped with the connection.
    let _ = app.emit(crate::ssh_prompt::PROMPT_EVENT, event);
}

/// Why a list or a delete did not work. Text for the log; the window says it
/// in the person's language.
#[derive(Debug, Serialize)]
pub struct PasswordFailure {
    pub message: String,
}

fn failure(message: impl Into<String>) -> PasswordFailure {
    PasswordFailure {
        message: message.into(),
    }
}

/// The saved passwords of a device, for the device window.
#[tauri::command]
pub async fn device_ssh_passwords(
    device_id: String,
    app: tauri::AppHandle,
) -> Result<Vec<SavedView>, PasswordFailure> {
    let device = DeviceId::new(&device_id).map_err(|e| failure(e.to_string()))?;
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let catalog = app.state::<CatalogState>();
        // Nothing saved: answer without opening the store.
        if catalog
            .ssh_passwords_of(&device)
            .map_err(|e| failure(e.message))?
            .is_empty()
        {
            return Ok(Vec::new());
        }
        let store = system_store().ok_or_else(|| failure("no credential store"))?;
        list_passwords(&catalog, &*store, &device).map_err(failure)
    })
    .await
    .map_err(|_| failure("the list was interrupted"))?
}

/// Delete one saved password, from the device window.
#[tauri::command]
pub async fn device_ssh_password_delete(
    device_id: String,
    user: String,
    host: String,
    port: u16,
    app: tauri::AppHandle,
) -> Result<(), PasswordFailure> {
    let device = DeviceId::new(&device_id).map_err(|e| failure(e.to_string()))?;
    let target = SshTarget::new(&user, &host, port);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let catalog = app.state::<CatalogState>();
        let store = system_store().ok_or_else(|| failure("no credential store"))?;
        delete_password(&catalog, &*store, &device, &target).map_err(failure)
    })
    .await
    .map_err(|_| failure("the delete was interrupted"))?
}

#[cfg(test)]
#[path = "ssh_password_tests.rs"]
mod tests;
