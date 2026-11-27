//! Saved serial login passwords on the app side (T134, DESIGN.md 4.13.3, ADR-0051):
//! saving one after a login, listing and deleting them, and reading all of them for
//! the redaction of what leaves for a model.
//!
//! A password lives only in the credential store and in memory while it is used.
//! `devices.json` holds the index of users, never a password (RL-03). What goes to
//! the window is a user name and whether the store still has it (RL-15).

use std::sync::Arc;

use serde::Serialize;
use serux_agent::Zeroizing;
use serux_console::{LoginAnswer, LoginSecrets};
use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use crate::catalog::{CatalogError, CatalogState};
use crate::ssh_password::PasswordStore;
use crate::ssh_prompt::{PromptEvent, Prompts, SaveAction};

/// The part of the device catalog a login needs: which users are saved on the
/// device. The catalog is a Tauri managed state, not an `Arc`, so a login that
/// outlives the call that made it reads it through this instead of owning it.
pub trait LoginCatalog: Send + Sync {
    fn login_passwords_of(&self, device: &DeviceId) -> Result<Vec<LoginTarget>, CatalogError>;
    fn has_login_password(&self, device: &DeviceId, target: &LoginTarget) -> bool;
}

impl LoginCatalog for CatalogState {
    fn login_passwords_of(&self, device: &DeviceId) -> Result<Vec<LoginTarget>, CatalogError> {
        CatalogState::login_passwords_of(self, device)
    }
    fn has_login_password(&self, device: &DeviceId, target: &LoginTarget) -> bool {
        CatalogState::has_login_password(self, device, target)
    }
}

/// Where one login gets its user name and password, as an `Env` hands it over.
/// `LoginSecrets` is not object safe; this is its boxed face, plus the one thing
/// the caller does after the login: offer to save a password the person typed.
pub trait LoginSource: Send {
    fn ask<'a>(&'a mut self) -> serux_agent::web::BoxFuture<'a, LoginAnswer>;
    /// The login ended; `succeeded` is whether the shell was reached.
    fn finished(&mut self, succeeded: bool);
}

impl LoginSource for AppLoginSecrets {
    fn ask<'a>(&'a mut self) -> serux_agent::web::BoxFuture<'a, LoginAnswer> {
        Box::pin(LoginSecrets::ask(self))
    }
    fn finished(&mut self, succeeded: bool) {
        self.offer_save(succeeded);
    }
}

// `'a` and not the default `'static`: the compiler asks for the impl at every
// lifetime when it checks that the future of a call is `Send`.
impl<'a> LoginSecrets for Box<dyn LoginSource + 'a> {
    fn ask(&mut self) -> impl std::future::Future<Output = LoginAnswer> + Send {
        (**self).ask()
    }
}

/// The catalog of the running app, found again on each call through the handle.
pub struct AppCatalog(pub tauri::AppHandle);

impl LoginCatalog for AppCatalog {
    fn login_passwords_of(&self, device: &DeviceId) -> Result<Vec<LoginTarget>, CatalogError> {
        use tauri::Manager;
        self.0.state::<CatalogState>().login_passwords_of(device)
    }
    fn has_login_password(&self, device: &DeviceId, target: &LoginTarget) -> bool {
        use tauri::Manager;
        self.0
            .state::<CatalogState>()
            .has_login_password(device, target)
    }
}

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

// ---- the secrets of one login ---------------------------------------------------

/// Saves a typed password after a login that worked: the user, then the password.
/// Production gives one that writes through the app's catalog and the system store.
pub type SaveLogin = Arc<dyn Fn(&LoginTarget, &[u8]) -> Result<(), String> + Send + Sync>;

/// Shows a question to the window. Best effort: a window that is gone cannot answer.
pub type Emit = Arc<dyn Fn(PromptEvent) + Send + Sync>;

/// Where the user name and the password of one serial login come from (ADR-0051):
/// the saved password the model named, or else the person at a secure input box.
///
/// A password typed this time is kept here, zeroed on drop, only so that a login
/// that worked can offer to save it. The model sees neither the user's answer nor
/// the password; it gets the result of `login` (RL-03).
pub struct AppLoginSecrets {
    catalog: Arc<dyn LoginCatalog>,
    store: Arc<dyn PasswordStore>,
    prompts: Arc<Prompts>,
    emit: Emit,
    device: DeviceId,
    connection: String,
    credential_ref: Option<String>,
    save: SaveLogin,
    typed: Option<(String, WriteBytes)>,
}

impl AppLoginSecrets {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        catalog: Arc<dyn LoginCatalog>,
        store: Arc<dyn PasswordStore>,
        prompts: Arc<Prompts>,
        emit: Emit,
        device: DeviceId,
        connection: &str,
        credential_ref: Option<String>,
        save: SaveLogin,
    ) -> Self {
        Self {
            catalog,
            store,
            prompts,
            emit,
            device,
            connection: connection.to_owned(),
            credential_ref,
            save,
            typed: None,
        }
    }

    /// The saved user the model named, if the reference names one of this device's.
    fn named_user(&self) -> Option<LoginTarget> {
        let wanted = self.credential_ref.as_deref()?;
        self.catalog
            .login_passwords_of(&self.device)
            .ok()?
            .into_iter()
            .find(|t| t.credential_ref(&self.device).to_string() == wanted)
    }

    /// After a login that worked with a typed password, ask whether to save it
    /// (ADR-0051 L2). The terminal does not wait. Only when the store keeps what it
    /// is given and this user is not saved already. The password copy moves into the
    /// answer's action and is zeroed when it runs or is dropped.
    pub fn offer_save(&mut self, succeeded: bool) {
        let Some((user, password)) = self.typed.take() else {
            return;
        };
        let target = LoginTarget::new(&user);
        if !succeeded
            || !self.store.persistent()
            || self.catalog.has_login_password(&self.device, &target)
        {
            return;
        }
        let save = Arc::clone(&self.save);
        let action: SaveAction = Box::new(move |yes| {
            if !yes {
                return Ok(());
            }
            save(&target, password.as_slice())
        });
        let event = self
            .prompts
            .offer_save_login(&self.connection, &user, action);
        (self.emit)(event);
    }
}

impl LoginSecrets for AppLoginSecrets {
    async fn ask(&mut self) -> LoginAnswer {
        if let Some(target) = self.named_user() {
            match self.store.load(&target.credential_ref(&self.device)) {
                Ok(password) => {
                    return LoginAnswer::Credentials {
                        user: target.user,
                        password,
                        saved: true,
                    }
                }
                // The index has it and the store does not: as if never saved.
                Err(CredentialError::NotFound) => {}
                // A store that cannot be read stops the login instead of asking
                // (DESIGN.md 4.14.2); the model is told there is no credential.
                Err(_) => return LoginAnswer::NoCredential,
            }
        }
        let (event, answer) = self.prompts.ask_login(&self.connection);
        (self.emit)(event);
        match answer.await {
            Ok(Some((user, password))) => {
                self.typed = Some((
                    user.clone(),
                    WriteBytes::secret(password.as_slice().to_vec()),
                ));
                LoginAnswer::Credentials {
                    user,
                    password,
                    saved: false,
                }
            }
            _ => LoginAnswer::Cancelled,
        }
    }
}

// ---- commands of the device window --------------------------------------------

/// Why a list or a delete did not work. Text for the log; the window says it in the
/// person's language.
#[derive(Debug, Serialize)]
pub struct LoginFailure {
    pub message: String,
}

fn failure(message: impl Into<String>) -> LoginFailure {
    LoginFailure {
        message: message.into(),
    }
}

/// The saved serial login passwords of a device, for the device window.
#[tauri::command]
pub async fn device_login_passwords(
    device_id: String,
    app: tauri::AppHandle,
) -> Result<Vec<LoginView>, LoginFailure> {
    let device = DeviceId::new(&device_id).map_err(|e| failure(e.to_string()))?;
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let catalog = app.state::<CatalogState>();
        // Nothing saved: answer without opening the store.
        if catalog
            .login_passwords_of(&device)
            .map_err(|e| failure(e.message))?
            .is_empty()
        {
            return Ok(Vec::new());
        }
        let store =
            crate::ssh_password::system_store().ok_or_else(|| failure("no credential store"))?;
        list_logins(&catalog, &*store, &device).map_err(failure)
    })
    .await
    .map_err(|_| failure("the list was interrupted"))?
}

/// Delete one saved serial login password, from the device window.
#[tauri::command]
pub async fn device_login_password_delete(
    device_id: String,
    user: String,
    app: tauri::AppHandle,
) -> Result<(), LoginFailure> {
    let device = DeviceId::new(&device_id).map_err(|e| failure(e.to_string()))?;
    let target = LoginTarget::new(&user);
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let catalog = app.state::<CatalogState>();
        let store =
            crate::ssh_password::system_store().ok_or_else(|| failure("no credential store"))?;
        delete_login(&catalog, &*store, &device, &target).map_err(failure)
    })
    .await
    .map_err(|_| failure("the delete was interrupted"))?
}

#[cfg(test)]
#[path = "serial_login_tests.rs"]
mod tests;
