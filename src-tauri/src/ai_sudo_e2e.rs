//! T176, DESIGN.md 4.7.2, ADR-0058, RL-03, AC-04: the model runs `sudo` on a serial
//! console. The password is the one saved login password, or what the person types at the
//! secure input box. It reaches the console and nowhere else: not the model, the audit, nor
//! any file of the session. A canary password goes through the run and is looked for after.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig and readers.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serux_agent::web::BoxFuture;
use serux_console::testkit::FakeConsole;
use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_store::meta::CredentialRef;
use serux_types::ids::DeviceId;
use serux_types::secret::WriteBytes;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{action_events, attach, attach_ssh, run_call, ssh_call, tool_results, SSH_ID};
use crate::ai_approve::{Answer, Approvals, Card};
use crate::catalog::CatalogError;
use crate::serial_login::LoginCatalog;
use crate::ssh_password::PasswordStore;
use crate::ssh_prompt::Prompts;
use crate::sudo_secret::SudoSecret;

const CANARY: &str = "CANARY-sudo-e2e-pw-4d1e";

/// Approves every card.
struct Yes;

impl Approvals for Yes {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        let nonce = card.nonce;
        Box::pin(async move {
            Answer::Approve {
                nonce,
                acknowledged: true,
                edited: None,
                remember: None,
            }
        })
    }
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
struct Store(Mutex<HashMap<String, Vec<u8>>>);

impl PasswordStore for Store {
    fn persistent(&self) -> bool {
        true
    }
    fn save(&self, r: &CredentialRef, s: &WriteBytes) -> Result<(), CredentialError> {
        self.0
            .lock()
            .unwrap()
            .insert(r.to_string(), s.as_slice().to_vec());
        Ok(())
    }
    fn load(&self, r: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        match self.0.lock().unwrap().get(&r.to_string()) {
            Some(v) => Ok(WriteBytes::secret(v.clone())),
            None => Err(CredentialError::NotFound),
        }
    }
    fn delete(&self, _: &CredentialRef) -> Result<(), CredentialError> {
        Ok(())
    }
}

/// A password source for the device whose one saved login password is `password`.
fn saved(password: &str) -> SudoSecret {
    let device = DeviceId::new("thor-a").unwrap();
    let target = LoginTarget::new("root");
    let store = Store::default();
    store
        .save(
            &target.credential_ref(&device),
            &WriteBytes::secret(password.as_bytes().to_vec()),
        )
        .unwrap();
    SudoSecret::new(
        Arc::new(Catalog(vec![target])),
        Arc::new(store),
        Arc::new(Prompts::default()),
        Arc::new(|_| {}),
        device,
        super::CONSOLE,
    )
}

fn start(console: Arc<FakeConsole>, secret: Option<SudoSecret>) -> (Rig, Arc<FakeConsole>) {
    let replies = vec![run_call("c1", "sudo dmesg", None), answer()];
    let r = rig_with(replies, Arc::new(Yes));
    private_endpoint(&r);
    attach(&r, &console);
    *r.env.sudo.lock().unwrap() = secret;
    r.bind(super::CONSOLE);
    (r, console)
}

/// Every file under the session directory, as text, for the canary search.
fn everything_written(r: &Rig) -> String {
    r.env
        .sessions
        .flush("thor-a", time::OffsetDateTime::now_utc())
        .expect("flush");
    let mut all = String::new();
    for entry in std::fs::read_dir(&r.session).expect("dir").flatten() {
        if let Ok(text) = std::fs::read_to_string(entry.path()) {
            all.push_str(&text);
        }
    }
    all
}

#[test]
fn sudo_e2e_the_saved_login_password_answers_the_prompt_and_goes_nowhere_else() {
    let console = FakeConsole::new()
        .with_sudo(CANARY)
        .with_command("dmesg", "[    0.1] boot\r\n");
    let (r, console) = start(console, Some(saved(CANARY)));

    r.send("read the kernel log").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("状态：succeeded"), "{}", result.1);
    assert!(result.1.contains("boot"), "{}", result.1);
    assert!(
        String::from_utf8_lossy(&console.written()).contains(CANARY),
        "the password reached the console"
    );
    // RL-03: not in the request the model saw, not in a file of the session.
    let requests = format!("{:?}", r.adapter.requests());
    assert!(!requests.contains(CANARY), "the model never sees it");
    assert!(!everything_written(&r).contains(CANARY), "no file holds it");
    // `credential.filled` is on record, with the purpose and no password.
    let events = std::fs::read_to_string(r.session.join("events.jsonl")).expect("events");
    let filled = events
        .lines()
        .find(|l| l.contains("credential.filled"))
        .unwrap_or_else(|| panic!("no credential.filled in {events}"));
    assert!(filled.contains("serial_sudo"), "{filled}");
    assert!(!events.contains(CANARY), "the audit holds no password");
    assert!(action_events(&r).contains(&"action.started".to_owned()));
}

#[test]
fn sudo_e2e_a_wrong_password_ends_the_action_as_failed_and_is_not_tried_again() {
    let console = FakeConsole::new()
        .with_sudo("the-real-one")
        .with_command("dmesg", "[    0.1] boot\r\n");
    let (r, console) = start(console, Some(saved(CANARY)));

    r.send("read the kernel log").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(result.1.contains("状态：failed"), "{}", result.1);
    assert!(result.1.contains("auth_failed"), "{}", result.1);
    assert_eq!(
        String::from_utf8_lossy(&console.written())
            .matches(CANARY)
            .count(),
        1,
        "the password was typed once"
    );
}

#[test]
fn sudo_e2e_without_a_password_source_the_command_is_not_rewritten_and_nothing_secret_is_sent() {
    let console = FakeConsole::new()
        .with_sudo(CANARY)
        .with_command("sudo dmesg", "[    0.1] boot\r\n");
    let (r, console) = start(console, None);

    r.send("read the kernel log").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let typed = String::from_utf8_lossy(&console.written()).into_owned();
    assert!(!typed.contains(CANARY));
    assert!(!typed.contains("SRX_SUDO"), "{typed}");
}

/// A password source for the SSH connection, whose one saved login password is `password`.
fn saved_for_ssh(password: &str) -> SudoSecret {
    let device = DeviceId::new("thor-a").unwrap();
    let target = LoginTarget::new("tester");
    let store = Store::default();
    store
        .save(
            &target.credential_ref(&device),
            &WriteBytes::secret(password.as_bytes().to_vec()),
        )
        .unwrap();
    SudoSecret::new(
        Arc::new(Catalog(vec![target])),
        Arc::new(store),
        Arc::new(Prompts::default()),
        Arc::new(|_| {}),
        device,
        SSH_ID,
    )
}

#[test]
fn sudo_e2e_ssh_exec_answers_the_prompt_with_the_saved_password_and_it_goes_nowhere_else() {
    let replies = vec![ssh_call("c1", "sudo dmesg"), answer()];
    let r = rig_with(replies, Arc::new(Yes));
    private_endpoint(&r);
    let server = attach_ssh(&r);
    *r.env.sudo.lock().unwrap() = Some(saved_for_ssh(crate::exec_e2e::SUDO_PASSWORD));
    r.bind(SSH_ID);

    r.send("read the kernel log").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let result = &tool_results(&r, 1)[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("状态：succeeded"), "{}", result.1);
    let stdin = server.seen.lock().unwrap().stdin.clone();
    assert!(
        String::from_utf8_lossy(&stdin).contains(crate::exec_e2e::SUDO_PASSWORD),
        "the server got the password on its stdin"
    );
    let requests = format!("{:?}", r.adapter.requests());
    assert!(!requests.contains(crate::exec_e2e::SUDO_PASSWORD));
    assert!(!everything_written(&r).contains(crate::exec_e2e::SUDO_PASSWORD));
    let events = std::fs::read_to_string(r.session.join("events.jsonl")).expect("events");
    assert!(events.contains("credential.filled"), "{events}");
    assert!(events.contains("ssh_sudo"), "{events}");
}
