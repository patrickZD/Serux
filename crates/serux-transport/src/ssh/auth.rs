//! How an SSH connection proves who the user is (F-SSH-01, T30).
//!
//! Three methods: password, public key (Ed25519, ECDSA, RSA in OpenSSH
//! format), and keyboard-interactive. One method is chosen per connection and
//! tried once. A refusal is `AuthFailed`: the client never falls back to
//! another method or another credential, and never asks again (F-CRED-03).
//!
//! Credentials arrive as `WriteBytes` so they share the zero-on-drop buffer and
//! the redacted `Debug` of the rest of the system (RL-03). The `russh` calls take
//! `String`, so a short-lived copy of the password exists inside the library;
//! this module does not log or keep it.

use std::sync::Arc;

use russh::client::{self, Handler, KeyboardInteractiveAuthResponse};
use russh::keys::{decode_secret_key, PrivateKey, PrivateKeyWithHashAlg};
use serux_types::secret::WriteBytes;

use super::error::SshError;

#[derive(Clone)]
pub struct SshAuth(Method);

#[derive(Clone)]
enum Method {
    Password(Arc<WriteBytes>),
    PublicKey(Arc<PrivateKey>),
    KeyboardInteractive(Arc<WriteBytes>),
}

// Never prints a credential, not even its length (RL-03).
impl std::fmt::Debug for SshAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self.0 {
            Method::Password(_) => "Password",
            Method::PublicKey(_) => "PublicKey",
            Method::KeyboardInteractive(_) => "KeyboardInteractive",
        };
        write!(f, "{kind}(<redacted>)")
    }
}

impl SshAuth {
    pub fn password(password: WriteBytes) -> Self {
        Self(Method::Password(Arc::new(password)))
    }

    /// Answer every keyboard-interactive prompt of the first round with `password`.
    pub fn keyboard_interactive(password: WriteBytes) -> Self {
        Self(Method::KeyboardInteractive(Arc::new(password)))
    }

    /// Read an OpenSSH private key. An encrypted key needs its `passphrase`; a
    /// wrong or missing one is reported here, before any connection is made, so
    /// the server never sees an attempt that could not succeed.
    pub fn public_key(
        openssh_text: &str,
        passphrase: Option<WriteBytes>,
    ) -> Result<Self, SshError> {
        let phrase = match &passphrase {
            Some(p) => Some(utf8(p, "key passphrase")?),
            None => None,
        };
        // The library's error text is not forwarded: it can describe key material.
        let key = decode_secret_key(openssh_text, phrase).map_err(|e| {
            let why = match e {
                russh::keys::Error::KeyIsEncrypted => {
                    "the key is encrypted and needs its passphrase"
                }
                _ => "the private key cannot be read, or the passphrase is wrong",
            };
            SshError::InvalidSetting(why.to_owned())
        })?;
        Ok(Self(Method::PublicKey(Arc::new(key))))
    }
}

fn utf8<'a>(bytes: &'a WriteBytes, what: &str) -> Result<&'a str, SshError> {
    std::str::from_utf8(bytes.as_slice())
        .map_err(|_| SshError::InvalidSetting(format!("the {what} is not valid UTF-8")))
}

fn lib(e: russh::Error) -> SshError {
    SshError::Other(e.to_string())
}

/// Try the chosen method once. `Ok` means the server accepted it.
pub(super) async fn authenticate<H: Handler>(
    session: &mut client::Handle<H>,
    user: &str,
    auth: &SshAuth,
) -> Result<(), SshError> {
    let accepted = match &auth.0 {
        Method::Password(password) => {
            let text = utf8(password, "password")?;
            session
                .authenticate_password(user, text)
                .await
                .map_err(lib)?
                .success()
        }
        Method::PublicKey(key) => by_key(session, user, key).await?,
        Method::KeyboardInteractive(password) => by_keyboard(session, user, password).await?,
    };
    if accepted {
        Ok(())
    } else {
        Err(SshError::AuthFailed)
    }
}

async fn by_key<H: Handler>(
    session: &mut client::Handle<H>,
    user: &str,
    key: &Arc<PrivateKey>,
) -> Result<bool, SshError> {
    // RSA needs a hash chosen with the server; the other key types ignore it.
    let hash = if key.algorithm().is_rsa() {
        session
            .best_supported_rsa_hash()
            .await
            .map_err(lib)?
            .flatten()
    } else {
        None
    };
    let result = session
        .authenticate_publickey(user, PrivateKeyWithHashAlg::new(key.clone(), hash))
        .await
        .map_err(lib)?;
    Ok(result.success())
}

/// Answer the first round of prompts with the password. A later round that asks
/// something again is not answered: it would send the same credential twice, or
/// need a second factor this version cannot supply (F-CRED-03).
async fn by_keyboard<H: Handler>(
    session: &mut client::Handle<H>,
    user: &str,
    password: &WriteBytes,
) -> Result<bool, SshError> {
    let text = utf8(password, "password")?;
    let mut reply = session
        .authenticate_keyboard_interactive_start(user, None)
        .await
        .map_err(lib)?;
    let mut answered = false;
    loop {
        match reply {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let answers = if prompts.is_empty() {
                    Vec::new()
                } else if answered {
                    return Ok(false);
                } else {
                    answered = true;
                    vec![text.to_owned(); prompts.len()]
                };
                reply = session
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                    .map_err(lib)?;
            }
        }
    }
}
