//! `sudo` on a console that echoes (serial, and the PTY shell of an SSH connection):
//! DESIGN.md 4.8.5, ADR-0058 D3, D4, D7.
//!
//! A command that starts with `sudo` is rewritten so that sudo prints a prompt only this
//! action knows (`sudo::rewrite_for_echo`). When the prompt appears, three things happen
//! in this order, and any of them can stop the run: the terminal is checked for echo, the
//! password is fetched, `credential.filled` is recorded, and only then the password is
//! written (RL-03, RL-10). A second prompt means the password was wrong: the run stops
//! and nothing is tried again (F-CRED-03).

use std::time::{Duration, Instant};

use serde_json::json;
use serux_transport::ssh::SecretFuture;
use serux_transport::ByteLink;
use serux_types::event::{Actor, EventType};
use serux_types::secret::WriteBytes;
use tokio::sync::broadcast::error::RecvError;

use crate::execute::{ActionEvent, ActionLog};
use crate::sentinel::WrapError;
use crate::sudo::{self, PromptWatcher};

/// Typed at the prompt to see whether the terminal echoes. A control character that no
/// output contains by chance; a terminal that echoes control keys shows it as `^_`.
const PROBE: u8 = 0x1f;
/// Ctrl+U: kills what is on the line, so the probe never reaches sudo.
const KILL_LINE: u8 = 0x15;
/// How long an echo of the probe is waited for.
const ECHO_WAIT: Duration = Duration::from_millis(300);

/// What a serial run needs to answer a `sudo` prompt.
pub struct SerialSudo<'a> {
    /// A fresh random value for this action; letters and digits only.
    pub nonce: &'a str,
    /// Which credential the password comes from. The audit holds this, never the password.
    pub credential_ref: &'a str,
    /// Called at the first prompt. `None` means no password is given (the person
    /// cancelled the secure input, or none is saved): the run is stopped.
    pub password: &'a mut (dyn FnMut() -> SecretFuture + Send),
}

impl std::fmt::Debug for SerialSudo<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SerialSudo")
            .field("credential_ref", &self.credential_ref)
            .finish_non_exhaustive()
    }
}

/// A command rewritten for sudo, with what answers its prompt.
pub(crate) struct Rewrite<'a> {
    pub drive: SudoDrive<'a>,
    /// The line to type.
    pub wire: String,
    /// The same, for the audit.
    pub shown: String,
}

pub(crate) struct SudoDrive<'a> {
    watcher: PromptWatcher,
    credential_ref: String,
    password: &'a mut (dyn FnMut() -> SecretFuture + Send),
    prompts: u32,
    action_id: String,
    connection: String,
}

impl<'a> SudoDrive<'a> {
    /// `None` when `command` does not start with `sudo`: it is sent as it is.
    pub(crate) fn plan(
        sudo: SerialSudo<'a>,
        command: &str,
        shown: &str,
        connection: &str,
    ) -> Result<Option<Rewrite<'a>>, WrapError> {
        let marker = sudo::marker(sudo.nonce).ok_or(WrapError)?;
        let Some(wire) = sudo::rewrite_for_echo(command, sudo.nonce) else {
            return Ok(None);
        };
        let shown = sudo::rewrite_for_echo(shown, sudo.nonce).unwrap_or_else(|| shown.to_owned());
        let drive = Self {
            watcher: PromptWatcher::new(&marker),
            credential_ref: sudo.credential_ref.to_owned(),
            password: sudo.password,
            prompts: 0,
            action_id: String::new(),
            connection: connection.to_owned(),
        };
        Ok(Some(Rewrite { drive, wire, shown }))
    }

    /// Known only once the action is authorized.
    pub(crate) fn bind(&mut self, action_id: &str) {
        action_id.clone_into(&mut self.action_id);
    }

    /// Look at what the console printed. `Some(reason)` ends the run with that reason.
    pub(crate) async fn on_chunk(
        &mut self,
        bytes: &[u8],
        link: &dyn ByteLink,
        log: &dyn ActionLog,
    ) -> Option<&'static str> {
        for _ in 0..self.watcher.feed(bytes) {
            self.prompts += 1;
            if self.prompts > 1 {
                return Some("auth_failed");
            }
            if let Some(why) = self.answer(link, log).await {
                return Some(why);
            }
        }
        None
    }

    async fn answer(&mut self, link: &dyn ByteLink, log: &dyn ActionLog) -> Option<&'static str> {
        // Echo first, so the person is not asked for a password that cannot be typed.
        if !echo_is_off(link).await {
            return Some("echo_on");
        }
        let Some(secret) = (self.password)().await else {
            return Some("user_cancelled");
        };
        let filled = ActionEvent {
            action_id: self.action_id.clone(),
            connection: self.connection.clone(),
            event_type: EventType::CredentialFilled,
            actor: Actor::System,
            payload: json!({ "purpose": "serial_sudo", "credential_ref": self.credential_ref }),
        };
        if log.append(filled).is_err() {
            return Some("audit_failed");
        }
        link.write(secret).err().map(|_| "write_failed")
    }
}

/// Type one control character at the prompt and see whether it comes back. Silence for
/// `ECHO_WAIT` means the terminal does not echo, so a password typed next stays hidden.
/// The probe is killed from the line either way. A console that is too noisy to tell, or
/// a link that fails, counts as echoing: the password is not sent.
async fn echo_is_off(link: &dyn ByteLink) -> bool {
    let mut rx = link.subscribe();
    if link.write(WriteBytes::Plain(vec![PROBE])).is_err() {
        return false;
    }
    let until = Instant::now() + ECHO_WAIT;
    let mut echoed = false;
    loop {
        match tokio::time::timeout_at(until.into(), rx.recv()).await {
            Ok(Ok(chunk)) => {
                let b = &chunk.bytes;
                if b.contains(&PROBE) || b.windows(2).any(|w| w == b"^_") {
                    echoed = true;
                    break;
                }
            }
            Ok(Err(RecvError::Lagged(_))) => {}
            Ok(Err(RecvError::Closed)) => return false,
            Err(_) => break,
        }
    }
    let killed = link.write(WriteBytes::Plain(vec![KILL_LINE])).is_ok();
    !echoed && killed
}
