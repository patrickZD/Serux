//! Where the password for a `sudo` prompt comes from (ADR-0058 D3).
//!
//! The device's saved login password is used only when exactly one is saved, because the
//! prompt asks for the password of whoever is logged in and Serux cannot tell which saved
//! user that is. With none, several, or a store that cannot be read, the person is asked at
//! the secure input box. Nothing here is guessed, and no wrong password is tried.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_store::meta::CredentialRef;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use crate::catalog::CatalogError;
use crate::serial_login::LoginCatalog;
use crate::ssh_password::PasswordStore;
use crate::ssh_prompt::{Answer, PromptBody, PromptEvent, Prompts};
use crate::sudo_secret::SudoSecret;

const SAVED: &str = "CANARY-saved-login-71c4";
const TYPED: &str = "CANARY-typed-sudo-02ae";

fn dev() -> DeviceId {
    DeviceId::new("thor-a").unwrap()
}

struct Catalog(Vec<LoginTarget>);

impl LoginCatalog for Catalog {
    fn login_passwords_of(&self, _: &DeviceId) -> Result<Vec<LoginTarget>, CatalogError> {
        Ok(self.0.clone())
    }
    fn has_login_password(&self, _: &DeviceId, t: &LoginTarget) -> bool {
        self.0.contains(t)
    }
}

#[derive(Default)]
struct Store {
    values: Mutex<HashMap<String, Vec<u8>>>,
    unreadable: bool,
}

impl PasswordStore for Store {
    fn persistent(&self) -> bool {
        true
    }
    fn save(&self, r: &CredentialRef, s: &WriteBytes) -> Result<(), CredentialError> {
        self.values
            .lock()
            .unwrap()
            .insert(r.to_string(), s.as_slice().to_vec());
        Ok(())
    }
    fn load(&self, r: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        if self.unreadable {
            return Err(CredentialError::Unavailable("locked".into()));
        }
        match self.values.lock().unwrap().get(&r.to_string()) {
            Some(v) => Ok(WriteBytes::secret(v.clone())),
            None => Err(CredentialError::NotFound),
        }
    }
    fn delete(&self, _: &CredentialRef) -> Result<(), CredentialError> {
        Ok(())
    }
}

struct Rig {
    secret: SudoSecret,
    prompts: Arc<Prompts>,
    shown: Arc<Mutex<Vec<PromptEvent>>>,
}

/// A source over a catalog that holds `users`, each saved in the store with `SAVED`.
fn rig(users: &[&str], unreadable: bool) -> Rig {
    let store = Store {
        unreadable,
        ..Store::default()
    };
    let targets: Vec<LoginTarget> = users.iter().map(|u| LoginTarget::new(u)).collect();
    for t in &targets {
        store
            .save(
                &t.credential_ref(&dev()),
                &WriteBytes::secret(SAVED.as_bytes().to_vec()),
            )
            .unwrap();
    }
    let prompts = Arc::new(Prompts::default());
    let shown = Arc::new(Mutex::new(Vec::new()));
    let sink = shown.clone();
    let secret = SudoSecret::new(
        Arc::new(Catalog(targets)),
        Arc::new(store),
        prompts.clone(),
        Arc::new(move |e| sink.lock().unwrap().push(e)),
        dev(),
        "com:thor",
    );
    Rig {
        secret,
        prompts,
        shown,
    }
}

/// The person answers the question `id`: typed text, or `None` for Cancel.
fn answer(prompts: &Prompts, id: &str, typed: Option<&str>) {
    prompts
        .answer(Answer {
            prompt_id: id.to_owned(),
            decision: None,
            secret: typed.map(str::to_owned),
            user: None,
            save: None,
            cancel: typed.is_none(),
        })
        .expect("answered");
}

fn asked(r: &Rig) -> Vec<PromptEvent> {
    r.shown.lock().unwrap().drain(..).collect()
}

#[tokio::test]
async fn sudo_secret_uses_the_one_saved_login_password_without_asking() {
    let mut r = rig(&["root"], false);

    let got = r.secret.fetch().await.expect("a password");

    assert_eq!(got.as_slice(), format!("{SAVED}\n").as_bytes());
    assert!(asked(&r).is_empty(), "the person is not bothered");
}

#[tokio::test]
async fn sudo_secret_asks_when_nothing_is_saved() {
    let mut r = rig(&[], false);
    let prompts = r.prompts.clone();
    let shown = r.shown.clone();
    let answerer = tokio::spawn(async move {
        // The question appears, then the person types.
        loop {
            let id = shown.lock().unwrap().first().map(|e| e.prompt_id.clone());
            if let Some(id) = id {
                answer(&prompts, &id, Some(TYPED));
                return;
            }
            tokio::task::yield_now().await;
        }
    });

    let got = r.secret.fetch().await.expect("a password");
    answerer.await.unwrap();

    assert_eq!(got.as_slice(), format!("{TYPED}\n").as_bytes());
    let events = asked(&r);
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0].body,
        PromptBody::Secret { label: "sudo" }
    ));
}

#[tokio::test]
async fn sudo_secret_does_not_pick_one_of_several_saved_passwords() {
    // Which account is logged in is not known, so a guess could try a wrong password.
    let mut r = rig(&["root", "admin"], false);
    let prompts = r.prompts.clone();
    let shown = r.shown.clone();
    tokio::spawn(async move {
        loop {
            let id = shown.lock().unwrap().first().map(|e| e.prompt_id.clone());
            if let Some(id) = id {
                answer(&prompts, &id, None);
                return;
            }
            tokio::task::yield_now().await;
        }
    });

    let got = r.secret.fetch().await;

    assert!(got.is_none(), "the person cancelled");
    assert_eq!(asked(&r).len(), 1, "it asked instead of choosing");
}

#[tokio::test]
async fn sudo_secret_asks_when_the_store_cannot_be_read_and_does_not_fall_back_silently() {
    let mut r = rig(&["root"], true);
    let prompts = r.prompts.clone();
    let shown = r.shown.clone();
    tokio::spawn(async move {
        loop {
            let id = shown.lock().unwrap().first().map(|e| e.prompt_id.clone());
            if let Some(id) = id {
                answer(&prompts, &id, Some(TYPED));
                return;
            }
            tokio::task::yield_now().await;
        }
    });

    let got = r.secret.fetch().await.expect("typed");

    assert_eq!(got.as_slice(), format!("{TYPED}\n").as_bytes());
    assert_eq!(asked(&r).len(), 1);
}

#[tokio::test]
async fn sudo_secret_never_shows_a_password_in_what_goes_to_the_window() {
    let mut r = rig(&["root"], false);
    let _ = r.secret.fetch().await;
    let seen = format!("{:?}", asked(&r));
    assert!(!seen.contains(SAVED));
}
