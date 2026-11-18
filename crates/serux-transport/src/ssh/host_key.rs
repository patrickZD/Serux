//! Host key checking for SSH (F-SSH-02, RL-07, AC-11, T31).
//!
//! A server proves who it is with a host key. Serux keeps the keys the FAE has
//! accepted in its own `known_hosts` (OpenSSH format) and can read, never
//! write, the user's `~/.ssh/known_hosts` as a second source.
//!
//! The check runs during the key exchange, before the client sends any
//! authentication request, so waiting for the FAE's answer here is what keeps
//! credentials from reaching a server nobody has vouched for.
//!
//! Three outcomes: the key is recorded and matches (continue silently), the
//! host has no record (ask), or the host has records and none match (ask, with
//! the old and new fingerprints, and say plainly that this can be an attack).
//! Nothing is trusted by default: without an answer the connection is refused.

use std::fmt;
use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use russh::keys::known_hosts::known_host_keys_path;
use russh::keys::{HashAlg, PublicKey};

use super::error::SshError;

/// Why the FAE is being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyKind {
    /// No record for this host.
    Unknown,
    /// The host has a record and the key offered is not in it (RL-07).
    Changed,
}

/// What the FAE is shown. Fingerprints are SHA-256 in OpenSSH's `SHA256:...`
/// form, the same text `ssh-keygen -l` prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostKeyChallenge {
    pub kind: HostKeyKind,
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    /// Fingerprints already on record for this host. Empty for `Unknown`.
    pub recorded: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKeyDecision {
    Reject,
    /// Record the key and continue. For `Changed` it replaces the old record.
    Trust,
}

/// Asks the FAE. It may take as long as the person needs.
pub type HostKeyVerifier = Arc<
    dyn Fn(HostKeyChallenge) -> Pin<Box<dyn Future<Output = HostKeyDecision> + Send>> + Send + Sync,
>;

#[derive(Clone)]
pub struct HostKeys {
    store: KnownHosts,
    verifier: HostKeyVerifier,
}

impl HostKeys {
    pub fn new(store: KnownHosts, verifier: HostKeyVerifier) -> Self {
        Self { store, verifier }
    }

    /// `Ok` means the key is trusted and, if it was new, already recorded.
    pub(super) async fn verify(
        &self,
        host: &str,
        port: u16,
        key: &PublicKey,
    ) -> Result<(), SshError> {
        let (kind, recorded) = match self.store.lookup(host, port, key)? {
            Lookup::Known => return Ok(()),
            Lookup::Unknown => (HostKeyKind::Unknown, Vec::new()),
            Lookup::Changed(old) => (HostKeyKind::Changed, old),
        };
        let challenge = HostKeyChallenge {
            kind,
            host: host.to_owned(),
            port,
            algorithm: key.algorithm().to_string(),
            fingerprint: fingerprint(key),
            recorded,
        };
        match (self.verifier)(challenge).await {
            HostKeyDecision::Reject => Err(match kind {
                HostKeyKind::Unknown => SshError::HostKeyRejected,
                HostKeyKind::Changed => SshError::HostKeyChanged,
            }),
            HostKeyDecision::Trust => {
                if kind == HostKeyKind::Changed {
                    self.store.forget(host, port)?;
                }
                self.store.record(host, port, key)
            }
        }
    }
}

// The verifier is a closure with nothing to print.
impl fmt::Debug for HostKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostKeys")
            .field("store", &self.store)
            .finish_non_exhaustive()
    }
}

pub(super) enum Lookup {
    Known,
    Unknown,
    Changed(Vec<String>),
}

/// Serux's own `known_hosts`, plus an optional read-only second file.
#[derive(Debug, Clone)]
pub struct KnownHosts {
    path: PathBuf,
    import: Option<PathBuf>,
}

fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// How OpenSSH names a host in `known_hosts`: bare on port 22, bracketed otherwise.
fn host_field(host: &str, port: u16) -> String {
    if port == 22 {
        host.to_owned()
    } else {
        format!("[{host}]:{port}")
    }
}

fn unreadable() -> SshError {
    // Not trusted on a read failure: a damaged file must not open the door.
    SshError::InvalidSetting("a known_hosts file cannot be read".to_owned())
}

impl KnownHosts {
    /// `path` is `<SERUX_HOME>/known_hosts`. It is created on the first record.
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            import: None,
        }
    }

    /// Also read `path` (normally `~/.ssh/known_hosts`). Serux never writes to it.
    #[must_use]
    pub fn importing(mut self, path: impl Into<PathBuf>) -> Self {
        self.import = Some(path.into());
        self
    }

    pub(super) fn lookup(
        &self,
        host: &str,
        port: u16,
        key: &PublicKey,
    ) -> Result<Lookup, SshError> {
        let mut recorded = Vec::new();
        for file in std::iter::once(&self.path).chain(self.import.as_ref()) {
            let found = known_host_keys_path(host, port, file).map_err(|_| unreadable())?;
            recorded.extend(found.into_iter().map(|(_, k)| k));
        }
        if recorded.iter().any(|k| k.key_data() == key.key_data()) {
            return Ok(Lookup::Known);
        }
        // Any record that does not match is a change, including one of another
        // key type: a server that suddenly offers a different type is not a
        // reason to ask the FAE a softer question.
        if recorded.is_empty() {
            return Ok(Lookup::Unknown);
        }
        Ok(Lookup::Changed(recorded.iter().map(fingerprint).collect()))
    }

    pub(super) fn record(&self, host: &str, port: u16, key: &PublicKey) -> Result<(), SshError> {
        let fail = |e: std::io::Error| SshError::Other(format!("cannot record the host key: {e}"));
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(fail)?;
        }
        let line = key
            .to_openssh()
            .map_err(|e| SshError::Other(e.to_string()))?;
        // Start a new line only if the file does not already end with one, so a
        // fresh file has no blank first line.
        let needs_break = std::fs::read(&self.path)
            .map(|bytes| {
                !bytes.is_empty()
                    && !bytes.ends_with(
                        b"
",
                    )
            })
            .unwrap_or(false);
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(fail)?;
        let prefix = if needs_break {
            "
"
        } else {
            ""
        };
        file.write_all(
            format!(
                "{prefix}{} {line}
",
                host_field(host, port)
            )
            .as_bytes(),
        )
        .map_err(fail)
    }

    /// Drop this host's own plain entries, so a replaced key leaves no old one.
    /// Entries the FAE hashed by hand are left, and so are those in the
    /// imported file: neither can match the new key, so the new record wins.
    pub(super) fn forget(&self, host: &str, port: u16) -> Result<(), SshError> {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return Ok(());
        };
        let target = host_field(host, port);
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| {
                let first = line.split(' ').next().unwrap_or("");
                line.starts_with('#') || !first.split(',').any(|h| h == target)
            })
            .collect();
        let mut out = kept.join("\n");
        if !out.is_empty() {
            out.push('\n');
        }
        write_replacing(&self.path, &out)
            .map_err(|e| SshError::Other(format!("cannot update known_hosts: {e}")))
    }
}

/// Write beside the file and rename, so a crash leaves the old file or the new one.
fn write_replacing(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}
