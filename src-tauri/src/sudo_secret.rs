//! Where the password for a `sudo` prompt comes from (ADR-0058 D3, DESIGN.md 4.7.2).
//!
//! The prompt asks for the password of the account that is logged in, and Serux cannot
//! tell which of a device's saved users that is. So a saved login password is used only
//! when exactly one is saved. With none, several, or a store that cannot be read, the
//! person is asked at the secure input box. Nothing is guessed and no wrong password is
//! tried (F-CRED-03). The password is only ever a `WriteBytes::Secret` (RL-03).

use std::sync::Arc;

use serux_console::password_line;
use serux_store::login_password::LoginTarget;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use crate::serial_login::{Emit, LoginCatalog};
use crate::ssh_password::PasswordStore;
use crate::ssh_prompt::Prompts;

/// What the audit calls the source when the person typed it.
const TYPED_REF: &str = "prompt";

#[derive(Clone)]
pub struct SudoSecret {
    catalog: Arc<dyn LoginCatalog>,
    store: Arc<dyn PasswordStore>,
    prompts: Arc<Prompts>,
    emit: Emit,
    device: DeviceId,
    connection: String,
}

impl SudoSecret {
    pub fn new(
        catalog: Arc<dyn LoginCatalog>,
        store: Arc<dyn PasswordStore>,
        prompts: Arc<Prompts>,
        emit: Emit,
        device: DeviceId,
        connection: &str,
    ) -> Self {
        Self {
            catalog,
            store,
            prompts,
            emit,
            device,
            connection: connection.to_owned(),
        }
    }

    /// The one saved user, when there is exactly one.
    fn only_saved(&self) -> Option<LoginTarget> {
        let mut saved = self.catalog.login_passwords_of(&self.device).ok()?;
        (saved.len() == 1).then(|| saved.remove(0))
    }

    /// What the audit records as the source: the reference of the one saved password, or
    /// `prompt` when the person is asked. A reference is a name, never the password.
    pub fn credential_ref(&self) -> String {
        self.only_saved().map_or_else(
            || TYPED_REF.to_owned(),
            |t| t.credential_ref(&self.device).to_string(),
        )
    }

    /// The password followed by a line ending, or `None` when the person cancels.
    pub async fn fetch(&mut self) -> Option<WriteBytes> {
        if let Some(target) = self.only_saved() {
            // A store that cannot be read is not a reason to stop: the person can type it.
            if let Ok(saved) = self.store.load(&target.credential_ref(&self.device)) {
                return Some(password_line(saved.as_slice()));
            }
        }
        let (event, answer) = self.prompts.ask_secret(&self.connection, "sudo");
        (self.emit)(event);
        let typed = answer.await.ok().flatten()?;
        Some(password_line(typed.as_slice()))
    }
}

#[cfg(test)]
#[path = "sudo_secret_tests.rs"]
mod tests;
