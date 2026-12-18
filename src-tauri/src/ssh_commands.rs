//! `session_open_ssh`, `session_reconnect` and `session_answer` (T35c,
//! DESIGN.md 4.14.2). Wiring only: the order of questions is in `ssh_session`,
//! the state watching in `ssh_monitor`, the questions in `ssh_prompt`.
//!
//! Connection parameters are not saved (t35-split §5). Since v0.2.5 a password
//! can be: a login with a typed password offers to save it, and the next login
//! to the same `user@host:port` on the device uses it (ADR-0050).

use std::net::{SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serux_network::{Mode, Verdict};
use serux_store::meta::ConnectionConfig;
use serux_transport::ssh::{
    HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshError, SshLink, SshSettings,
};
use serux_transport::{Batcher, ByteLink};
use serux_types::ids::{ConnectionId, ConnectionKind};
use serux_types::secret::WriteBytes;
use serux_types::status::ConnectionStatus;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};
use time::OffsetDateTime;

use crate::catalog::CatalogState;
use crate::device_session::{DeviceSessions, NewConnection, SessionError};
use crate::egress;
use crate::recording_pump::{self, Target};
use crate::serial_commands::{StateEvent, CONNECTION_STATE_EVENT};
use crate::serial_monitor::SwitchLink;
use crate::ssh_monitor::{self, Observed, Redial, RedialFuture, SshMonitor, SSH_POLL};
use crate::ssh_password;
use crate::ssh_prompt::{Answer, AnswerError, Prompts, PROMPT_EVENT};
use crate::ssh_session::{
    self, AuthChoice, ConnectError, Dialed, Dialer, SecretAsker, SecretFuture,
};
use crate::terminal::{stream_to_ui, Sessions};
use serux_store::ssh_password::SshTarget;

/// What the SSH dialog submits, camelCase as in `ui/src/ssh/api.ts`. No
/// credential is in it: secrets are asked for separately (DESIGN.md 4.14.2).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshForm {
    pub device_id: String,
    pub connection_name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: AuthForm,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AuthForm {
    Password,
    KeyboardInteractive,
    /// `key_text` is the private key file's contents, read by the dialog.
    #[serde(rename_all = "camelCase")]
    PublicKey {
        key_text: String,
        has_passphrase: bool,
    },
}

impl AuthForm {
    fn choice(&self) -> AuthChoice {
        match self {
            AuthForm::Password => AuthChoice::Password,
            AuthForm::KeyboardInteractive => AuthChoice::KeyboardInteractive,
            AuthForm::PublicKey {
                key_text,
                has_passphrase,
            } => AuthChoice::PublicKey {
                key_text: key_text.clone(),
                has_passphrase: *has_passphrase,
            },
        }
    }

    /// The name stored in `meta.json`, never the key.
    fn name(&self) -> &'static str {
        match self {
            AuthForm::Password => "password",
            AuthForm::KeyboardInteractive => "keyboard-interactive",
            AuthForm::PublicKey { .. } => "public-key",
        }
    }
}

/// Why opening failed, in words for the dialog. `kind` lets the dialog tell a
/// refused host key from a refused password.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshFailure {
    pub kind: &'static str,
    pub message: String,
}

impl SshFailure {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            kind: "error",
            message: message.into(),
        }
    }
}

/// The failure kind the dialog switches on. The message never holds a
/// credential: `SshError`'s text is written without one (RL-03).
pub fn failure_of(e: &ConnectError) -> SshFailure {
    let kind = match e {
        ConnectError::Cancelled => "cancelled",
        ConnectError::SavedCredential(_) => "credentialStore",
        ConnectError::SavedRejected => "savedRejected",
        ConnectError::Ssh(SshError::AuthFailed) => "authFailed",
        ConnectError::Ssh(SshError::HostKeyRejected) => "hostKeyRejected",
        ConnectError::Ssh(SshError::HostKeyChanged) => "hostKeyChanged",
        ConnectError::Ssh(SshError::Unreachable(_)) => "unreachable",
        ConnectError::Ssh(SshError::TimedOut) => "timedOut",
        ConnectError::Ssh(SshError::NotPermitted(_)) => "notPermitted",
        ConnectError::Ssh(_) => "error",
    };
    // A refusal says the same fixed thing whatever the target was.
    let message = match e {
        ConnectError::Ssh(SshError::NotPermitted(_)) => egress::REFUSED.to_owned(),
        other => other.to_string(),
    };
    SshFailure { kind, message }
}

/// `ssh:<name>`.
pub fn ssh_id(name: &str) -> Result<ConnectionId, SshFailure> {
    ConnectionId::new(ConnectionKind::Ssh, name)
        .map_err(|e| SshFailure::plain(format!("invalid connection name: {e}")))
}

/// The two checks and the resolution for one connection (DESIGN.md 4.18.1). The
/// first check is on the name as typed and runs before the name is looked up, so
/// a refused name is never resolved. The guard it returns is for the transport,
/// which asks again with the address it will really connect to.
fn plan(
    mode: Mode,
    host: &str,
    port: u16,
) -> Result<(SocketAddr, serux_transport::ssh::EgressGuard), SshError> {
    if let Verdict::Deny(why) = egress::check_typed(mode, host, port) {
        return Err(SshError::NotPermitted(why));
    }
    let address = resolve(host, port)?;
    Ok((address, egress::guard_for(mode, host, port, address)))
}

/// The first address `host` resolves to. A name that does not resolve is
/// `Unreachable`, not a crash.
pub fn resolve(host: &str, port: u16) -> Result<SocketAddr, SshError> {
    // The system resolver can turn an empty name into this machine, which would
    // connect to localhost without anyone asking for it.
    if host.trim().is_empty() {
        return Err(SshError::InvalidSetting("the host is empty".to_owned()));
    }
    if port == 0 {
        return Err(SshError::InvalidSetting("port 0 is not a port".to_owned()));
    }
    (host.trim(), port)
        .to_socket_addrs()
        .map_err(|e| SshError::Unreachable(e.to_string()))?
        .next()
        .ok_or_else(|| SshError::Unreachable("the name has no address".to_owned()))
}

/// Puts a question on the screen and waits for the answer. One per connection,
/// so a closed connection can refuse all of its questions at once.
struct UiAsker {
    app: AppHandle,
    prompts: Arc<Prompts>,
    connection: String,
}

impl SecretAsker for UiAsker {
    fn ask(&self, label: &'static str) -> SecretFuture {
        let (event, rx) = self.prompts.ask_secret(&self.connection, label);
        let sent = self.app.emit(PROMPT_EVENT, event);
        Box::pin(async move {
            if sent.is_err() {
                return None;
            }
            // A dropped sender (the connection closed) reads as a cancel.
            rx.await.ok().flatten()
        })
    }
}

/// The real connect. The host key question is put to the person through the
/// verifier, during the key exchange and before any authentication request.
struct SshDialer {
    app: AppHandle,
    prompts: Arc<Prompts>,
    connection: String,
    known_hosts: PathBuf,
    user: String,
    host: String,
    port: u16,
    size: (u16, u16),
    /// `network.enabled`, read when the connection was asked for.
    mode: Mode,
}

impl SshDialer {
    fn verifier(&self) -> HostKeyVerifier {
        let (app, prompts, connection) = (
            self.app.clone(),
            Arc::clone(&self.prompts),
            self.connection.clone(),
        );
        Arc::new(move |challenge| {
            let (event, rx) = prompts.ask_host_key(&connection, &challenge);
            let sent = app.emit(PROMPT_EVENT, event);
            Box::pin(async move {
                if sent.is_err() {
                    return HostKeyDecision::Reject;
                }
                rx.await.unwrap_or(HostKeyDecision::Reject)
            })
        })
    }
}

impl Dialer for SshDialer {
    fn dial(&self, auth: AuthChoice, secret: Option<WriteBytes>) -> ssh_session::DialFuture {
        let verifier = self.verifier();
        let known = self.known_hosts.clone();
        let (user, host, port, size) = (self.user.clone(), self.host.clone(), self.port, self.size);
        let mode = self.mode;
        Box::pin(async move {
            let (address, guard) = plan(mode, &host, port)?;
            let auth = build_auth(auth, secret)?;
            let settings = SshSettings::new(
                address,
                &user,
                auth,
                HostKeys::new(KnownHosts::at(known), verifier),
                guard,
            );
            let link = SshLink::connect(&settings, size.0, size.1).await?;
            Ok(Dialed {
                link: Arc::clone(&link) as Arc<dyn ByteLink>,
                watch: Arc::new(LinkWatch(link)),
            })
        })
    }
}

/// Turn the form's choice and the typed secret into the library's `SshAuth`.
fn build_auth(choice: AuthChoice, secret: Option<WriteBytes>) -> Result<SshAuth, SshError> {
    let missing = || SshError::InvalidSetting("a secret is required".to_owned());
    match choice {
        AuthChoice::Password => Ok(SshAuth::password(secret.ok_or_else(missing)?)),
        AuthChoice::KeyboardInteractive => {
            Ok(SshAuth::keyboard_interactive(secret.ok_or_else(missing)?))
        }
        AuthChoice::PublicKey {
            key_text,
            has_passphrase,
        } => {
            let phrase = if has_passphrase {
                Some(secret.ok_or_else(missing)?)
            } else {
                None
            };
            SshAuth::public_key(&key_text, phrase)
        }
    }
}

/// Reads the live `SshLink`'s state for the monitor.
struct LinkWatch(Arc<SshLink>);

impl Observed for LinkWatch {
    fn status(&self) -> ConnectionStatus {
        self.0.status()
    }
    fn reason(&self) -> Option<String> {
        self.0.status_reason()
    }
    fn close(&self) {
        let link = Arc::clone(&self.0);
        // `SshLink::close` is async; this is called from sync code.
        tauri::async_runtime::spawn(async move { link.close().await });
    }
    fn exec_link(&self) -> Option<Arc<SshLink>> {
        Some(Arc::clone(&self.0))
    }
    fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        // The request is queued to the link's own writer task, so this only
        // fails when the link is already gone. Async, so it runs on the runtime.
        let link = Arc::clone(&self.0);
        tauri::async_runtime::spawn(async move {
            let _ = link.resize(cols, rows).await;
        });
        Ok(())
    }
}

/// A reconnect: ask again, dial again. Questions are the same as for the first
/// open, so a changed host key is asked about again and a trusted one passes.
struct Reconnector {
    app: AppHandle,
    prompts: Arc<Prompts>,
    connection: String,
    known_hosts: PathBuf,
    form: SshForm,
}

impl Redial for Reconnector {
    fn redial(&self) -> RedialFuture {
        let dialer = SshDialer {
            app: self.app.clone(),
            prompts: Arc::clone(&self.prompts),
            connection: self.connection.clone(),
            known_hosts: self.known_hosts.clone(),
            user: self.form.user.clone(),
            host: self.form.host.clone(),
            port: self.form.port,
            size: (self.form.cols, self.form.rows),
            // Read again on every reconnect, so a changed setting applies.
            mode: current_mode(),
        };
        let asker = UiAsker {
            app: self.app.clone(),
            prompts: Arc::clone(&self.prompts),
            connection: self.connection.clone(),
        };
        let choice = self.form.auth.choice();
        // A saved password is used on a reconnect too; nothing is offered here.
        let login = {
            use tauri::Manager;
            ssh_password::for_login(
                &self.app.state::<CatalogState>(),
                &self.form.device_id,
                matches!(self.form.auth, AuthForm::Password),
                SshTarget::new(&self.form.user, &self.form.host, self.form.port),
            )
        };
        Box::pin(async move {
            ssh_session::connect(&dialer, &asker, login.loader.as_ref(), &choice).await
        })
    }
}

/// Everything that stays open for one SSH connection.
pub struct SshLive {
    pub device: String,
    pub id: ConnectionId,
    /// The name the person typed, shown on the tab.
    pub name: String,
    /// `user@host:port`, for the close confirmation.
    pub target: String,
    pub monitor: Arc<SshMonitor>,
    pub stop: Arc<AtomicBool>,
    /// What the settings window shows (F-SER-12). In memory only; the key text,
    /// passwords and passphrases are not in it (RL-03).
    pub settings: crate::session_settings::ConnectionSettings,
}

#[derive(Default)]
pub struct SshConnections {
    inner: Mutex<std::collections::HashMap<String, Arc<SshLive>>>,
}

impl SshConnections {
    /// The settings the connection `id` was opened with, if it is open.
    pub fn settings_of(&self, id: &str) -> Option<crate::session_settings::ConnectionSettings> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .map(|l| l.settings.clone())
    }

    /// The open SSH connections as the window draws them.
    pub fn views(&self) -> Vec<crate::session_list::SessionView> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(|l| {
                crate::session_list::SessionView::new(
                    &l.id.to_string(),
                    &l.device,
                    crate::session_list::Kind::Ssh,
                    &l.name,
                    &l.target,
                    &l.monitor.current(),
                )
            })
            .collect()
    }
    /// Register an already-built connection. Tests use it to stand one up
    /// without a real dial.
    #[cfg(test)]
    pub(crate) fn insert_for_test(&self, live: Arc<SshLive>) {
        self.put(live);
    }
    /// Pass a window size on to an SSH connection. An id that is not an open SSH
    /// connection is not an error: the same command serves serial ports too.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        match self.get(id) {
            Some(live) => live.monitor.resize(cols, rows),
            None => Ok(()),
        }
    }
    /// Whether `id` is an open SSH connection, and the link to run a command on.
    /// `None` for a serial port, an unknown id, or a connection that is down.
    pub fn exec_link(&self, id: &str) -> Option<Arc<SshLink>> {
        self.get(id)?.monitor.exec_link()
    }

    /// Is `id` an SSH connection of this app, whatever its state?
    pub fn is_ssh(&self, id: &str) -> bool {
        self.get(id).is_some()
    }
    fn put(&self, live: Arc<SshLive>) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(live.id.to_string(), live);
    }
    fn get(&self, id: &str) -> Option<Arc<SshLive>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }
    fn take(&self, id: &str) -> Option<Arc<SshLive>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
    }
}

/// What the UI gets back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshOpened {
    pub connection_id: String,
    pub token: u64,
}

/// `network.enabled` now. No home to read it from means `limited`, never open.
fn current_mode() -> Mode {
    serux_store::home::serux_home().map_or(Mode::Limited, |home| egress::mode_in(&home))
}

fn known_hosts_path() -> Result<PathBuf, SshFailure> {
    serux_store::home::serux_home()
        .map(|home| home.join("known_hosts"))
        .map_err(|e| SshFailure::plain(e.to_string()))
}

/// Tell the UI and the session record about a status change. The record is
/// best effort: a full disk must not hide the status from the screen.
fn report(
    app: &AppHandle,
    sessions: &DeviceSessions,
    device: &str,
    id: &ConnectionId,
    change: &crate::serial_monitor::StatusChange,
) {
    let _ = sessions.state_changed(
        device,
        id,
        change.status,
        change.reason.as_deref(),
        OffsetDateTime::now_utc(),
    );
    let _ = app.emit(CONNECTION_STATE_EVENT, StateEvent::of(id, change));
}

/// Open an SSH connection: ask what is needed, connect, record, stream.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn session_open_ssh(
    form: SshForm,
    on_data: Channel<InvokeResponseBody>,
    app: AppHandle,
    catalog: State<'_, CatalogState>,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    terminals: State<'_, Sessions>,
    live: State<'_, SshConnections>,
    prompts: State<'_, Arc<Prompts>>,
) -> Result<SshOpened, SshFailure> {
    let id = ssh_id(&form.connection_name)?;
    let name_for_tab = form.connection_name.clone();
    let device = catalog
        .snapshot_of(&form.device_id)
        .map_err(|e| SshFailure::plain(e.message))?;
    let known = known_hosts_path()?;
    let connection = id.to_string();
    let prompts = Arc::clone(&prompts);
    let dialer = SshDialer {
        app: app.clone(),
        prompts: Arc::clone(&prompts),
        connection: connection.clone(),
        known_hosts: known.clone(),
        user: form.user.clone(),
        host: form.host.clone(),
        port: form.port,
        size: (form.cols, form.rows),
        mode: current_mode(),
    };
    let asker = UiAsker {
        app: app.clone(),
        prompts: Arc::clone(&prompts),
        connection: connection.clone(),
    };
    let login = ssh_password::for_login(
        &catalog,
        &form.device_id,
        matches!(form.auth, AuthForm::Password),
        SshTarget::new(&form.user, &form.host, form.port),
    );
    let ssh_session::Connected {
        dialed,
        typed_password,
    } = ssh_session::connect_reporting(&dialer, &asker, login.loader.as_ref(), &form.auth.choice())
        .await
        .map_err(|e| failure_of(&e))?;
    let offer_prompts = Arc::clone(&prompts);

    let sessions = Arc::clone(&device_sessions);
    let registered = sessions.open(
        &device,
        NewConnection {
            id: id.clone(),
            display_name: form.connection_name.clone(),
            config: ConnectionConfig::Ssh {
                host: form.host.clone(),
                port: form.port,
                user: form.user.clone(),
                auth: form.auth.name().to_owned(),
            },
        },
        OffsetDateTime::now_utc(),
    );
    if let Err(e) = registered {
        // Nothing is left half open if the record cannot be made.
        dialed.watch.close();
        return Err(SshFailure::plain(match e {
            SessionError::Store(_) => "the session could not be recorded".to_owned(),
            other => other.to_string(),
        }));
    }

    let switch = SwitchLink::new();
    switch.set_inner(Some(Arc::clone(&dialed.link)));
    let device_id = device.id.as_str().to_owned();
    // Typed and pasted bytes are recorded as TX (RL-16). The monitor keeps the
    // switch itself, so a reconnect still swaps the link underneath.
    let link: Arc<dyn ByteLink> = crate::tx_record::record_tx(
        Arc::clone(&switch) as Arc<dyn ByteLink>,
        Arc::clone(&sessions),
        device_id.clone(),
        id.clone(),
    );
    let stop = Arc::new(AtomicBool::new(false));
    tauri::async_runtime::spawn(recording_pump::run(
        Arc::clone(&link),
        Target {
            sessions: Arc::clone(&sessions),
            device: device_id.clone(),
            id: id.clone(),
        },
        Arc::clone(&stop),
    ));
    // The line log and screen model subscribe on their own too (T62). A model
    // that cannot start never stops the manual terminal (RL-06).
    let model = sessions
        .start_term_model(&device_id, &id, Arc::clone(&link), Arc::clone(&stop))
        .ok();
    let batcher = Batcher::new(link.subscribe());
    let stop_terminal = terminals
        .attach(&connection, Arc::clone(&link), Box::new(|| {}))
        .map_err(|_| SshFailure::plain("the terminal could not be attached"))?;
    if let Some(model) = model {
        terminals.bind_model(&connection, model);
    }
    let token = terminals.token_of(&connection).unwrap_or(0);
    stream_to_ui(batcher, terminals.get(&connection), stop_terminal, on_data);

    let target = format!("{}@{}:{}", form.user, form.host, form.port);
    let settings_view = crate::session_settings::ConnectionSettings::of_ssh(&form);
    let monitor = Arc::new(SshMonitor::new(
        switch,
        dialed.watch,
        Box::new(Reconnector {
            app: app.clone(),
            prompts,
            connection: connection.clone(),
            known_hosts: known,
            form,
        }),
    ));
    {
        let (app, sessions, device_id, id) = (
            app.clone(),
            Arc::clone(&sessions),
            device_id.clone(),
            id.clone(),
        );
        tauri::async_runtime::spawn(ssh_monitor::run(
            Arc::clone(&monitor),
            SSH_POLL,
            Arc::clone(&stop),
            move |change| report(&app, &sessions, &device_id, &id, &change),
        ));
    }
    live.put(Arc::new(SshLive {
        device: device_id,
        id,
        name: name_for_tab,
        target,
        monitor,
        stop,
        settings: settings_view,
    }));
    // Last, once the connection is fully up: the person may answer at once.
    ssh_password::offer_after_login(&app, &offer_prompts, &connection, login, typed_password);
    Ok(SshOpened {
        connection_id: connection,
        token,
    })
}

/// Reconnect by hand. Asks again, including the host key if it changed.
#[tauri::command]
pub async fn session_reconnect(
    connection_id: String,
    app: AppHandle,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    live: State<'_, SshConnections>,
) -> Result<(), SshFailure> {
    let entry = live
        .get(&connection_id)
        .ok_or_else(|| SshFailure::plain("no SSH connection with this id"))?;
    let change = entry
        .monitor
        .reconnect()
        .await
        .map_err(|e| failure_of(&e))?;
    report(&app, &device_sessions, &entry.device, &entry.id, &change);
    Ok(())
}

/// Deliver the answer to a waiting question. The reply never contains the
/// answer, and a refused answer says only that it was refused.
#[tauri::command]
pub async fn session_answer(
    answer: Answer,
    prompts: State<'_, Arc<Prompts>>,
) -> Result<(), SshFailure> {
    // Saving a password writes the credential store, which may block briefly.
    let prompts = Arc::clone(&prompts);
    tauri::async_runtime::spawn_blocking(move || prompts.answer(answer))
        .await
        .map_err(|_| SshFailure::plain("the answer was interrupted"))?
        .map_err(answer_failure)
}

fn answer_failure(e: AnswerError) -> SshFailure {
    match e {
        AnswerError::Unknown => SshFailure::plain("that question is no longer waiting"),
        AnswerError::WrongKind => {
            SshFailure::plain("that is not the kind of answer the question asked for")
        }
        // The kind lets the window say it in the person's language. The text names
        // the store's failure, never the password (RL-03).
        AnswerError::SaveFailed(why) => SshFailure {
            kind: "saveFailed",
            message: why,
        },
    }
}

/// Close an SSH connection. Every question it still has waiting is refused.
/// Returns false when the id is not an SSH connection.
pub fn close_ssh(
    live: &SshConnections,
    prompts: &Prompts,
    sessions: &DeviceSessions,
    connection_id: &str,
) -> Result<bool, SessionError> {
    let Some(entry) = live.take(connection_id) else {
        return Ok(false);
    };
    entry.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    prompts.cancel_connection(connection_id);
    entry.monitor.user_close();
    sessions.close(&entry.device, &entry.id, OffsetDateTime::now_utc())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_network::DenyReason;
    use serux_transport::ssh::{HostKeyChallenge, HostKeyKind};

    #[test]
    fn the_failure_kind_tells_the_dialog_which_thing_went_wrong() {
        let cases = [
            (ConnectError::Cancelled, "cancelled"),
            (
                ConnectError::SavedCredential("locked".into()),
                "credentialStore",
            ),
            (ConnectError::Ssh(SshError::AuthFailed), "authFailed"),
            (
                ConnectError::Ssh(SshError::HostKeyRejected),
                "hostKeyRejected",
            ),
            (
                ConnectError::Ssh(SshError::HostKeyChanged),
                "hostKeyChanged",
            ),
            (ConnectError::Ssh(SshError::TimedOut), "timedOut"),
            (
                ConnectError::Ssh(SshError::Unreachable("refused".into())),
                "unreachable",
            ),
            (ConnectError::Ssh(SshError::Disconnected), "error"),
        ];
        for (error, kind) in cases {
            assert_eq!(failure_of(&error).kind, kind, "{error}");
        }
    }

    #[test]
    fn a_failure_serialises_in_camel_case() {
        let v = serde_json::to_value(failure_of(&ConnectError::Ssh(SshError::AuthFailed))).unwrap();

        assert_eq!(v["kind"], "authFailed");
        assert!(v["message"].as_str().is_some());
    }

    #[test]
    fn the_ssh_id_follows_the_name_rule() {
        assert_eq!(ssh_id("thor-a").unwrap().to_string(), "ssh:thor-a");
        assert!(ssh_id("Has Space").is_err());
        assert!(ssh_id("").is_err());
    }

    #[test]
    fn a_form_never_carries_a_secret_field() {
        // The dialog submits no credential; secrets come through session_answer.
        let form = serde_json::json!({
            "deviceId": "thor-a", "connectionName": "thor-ssh", "host": "192.0.2.10",
            "port": 22, "user": "nvidia", "auth": { "kind": "password" },
            "cols": 80, "rows": 24
        });

        let parsed: SshForm = serde_json::from_value(form).expect("a valid form");

        assert_eq!(parsed.auth.name(), "password");
        let dump = format!("{parsed:?}");
        assert!(!dump.to_lowercase().contains("secret"));
    }

    #[test]
    fn the_key_text_is_kept_out_of_meta_json() {
        let auth = AuthForm::PublicKey {
            key_text: "-----BEGIN OPENSSH PRIVATE KEY-----".into(),
            has_passphrase: false,
        };

        assert_eq!(auth.name(), "public-key");
    }

    #[test]
    fn an_unknown_auth_kind_is_refused_at_parse_time() {
        let form = serde_json::json!({
            "deviceId": "a", "connectionName": "b", "host": "h", "port": 22,
            "user": "u", "auth": { "kind": "telepathy" }, "cols": 80, "rows": 24
        });

        assert!(serde_json::from_value::<SshForm>(form).is_err());
    }

    #[test]
    fn a_missing_secret_is_an_invalid_setting_not_an_empty_password() {
        let err = build_auth(AuthChoice::Password, None).expect_err("refused");

        assert!(matches!(err, SshError::InvalidSetting(_)));
    }

    #[test]
    fn an_address_literal_resolves_without_touching_dns() {
        let addr = resolve("192.0.2.10", 2222).expect("a literal address");

        assert_eq!(addr.port(), 2222);
        assert_eq!(addr.ip().to_string(), "192.0.2.10");
    }

    #[test]
    fn a_host_that_cannot_be_looked_up_is_unreachable_not_a_crash() {
        // A name with a space is refused by the resolver without any network.
        let err = resolve("bad host name", 22).expect_err("not a host name");

        assert!(matches!(err, SshError::Unreachable(_)));
    }

    #[test]
    fn an_empty_host_is_refused_before_resolving() {
        // The system resolver can turn "" into this machine, so a blank host
        // would silently connect to localhost.
        for host in ["", "   "] {
            let err = resolve(host, 22).expect_err("a blank host is refused");

            assert!(matches!(err, SshError::InvalidSetting(_)), "{host:?}");
        }
    }

    #[test]
    fn a_refused_name_is_refused_for_the_network_setting_not_for_failing_to_resolve() {
        // A well-formed name under a mode that refuses it. The refusal is about the
        // setting, so it is the same whether or not the name could be looked up (on
        // some networks even an invalid name resolves, so this does not rely on DNS).
        let err = plan(Mode::Disabled, "no-such-host.invalid", 22).expect_err("refused");

        assert!(
            matches!(err, SshError::NotPermitted(DenyReason::Offline)),
            "{err:?}"
        );
    }

    #[test]
    fn an_allowed_name_goes_on_to_be_resolved() {
        let (addr, guard) = plan(Mode::Limited, "192.0.2.10", 2222).expect("allowed");

        assert_eq!(addr.to_string(), "192.0.2.10:2222");
        let asked = serux_network::Target::new("192.0.2.10", 2222, serux_network::Purpose::Ssh);
        assert_eq!(guard.verdict(&asked), serux_network::Verdict::Allow);
    }

    #[test]
    fn the_plan_refuses_a_blank_host_and_port_zero_before_anything_else_in_every_mode() {
        for mode in [Mode::Disabled, Mode::Limited, Mode::Full] {
            assert!(matches!(
                plan(mode, "  ", 22).expect_err("refused"),
                SshError::NotPermitted(DenyReason::Invalid)
            ));
            assert!(matches!(
                plan(mode, "192.0.2.10", 0).expect_err("refused"),
                SshError::NotPermitted(DenyReason::Invalid)
            ));
        }
    }

    #[test]
    fn the_guard_in_the_plan_follows_the_mode_and_not_only_the_first_check() {
        // The typed name passes the first check in every mode here. The guard the
        // plan returns must still refuse other addresses in the strict modes.
        let (_, limited) = plan(Mode::Limited, "192.0.2.10", 22).expect("allowed");
        let (_, disabled) = plan(Mode::Disabled, "127.0.0.1", 22).expect("allowed");
        let other = serux_network::Target::new("198.51.100.1", 22, serux_network::Purpose::Ssh);

        assert_eq!(
            limited.verdict(&other),
            Verdict::Deny(DenyReason::NotAllowed)
        );
        assert_eq!(disabled.verdict(&other), Verdict::Deny(DenyReason::Offline));
    }

    #[test]
    fn this_machine_is_allowed_when_the_network_is_disabled() {
        let (addr, _) = plan(Mode::Disabled, "127.0.0.1", 2222).expect("loopback");

        assert_eq!(addr.to_string(), "127.0.0.1:2222");
    }

    #[test]
    fn a_refusal_reaches_the_dialog_as_its_own_kind_with_a_message_that_names_no_target() {
        let f = failure_of(&ConnectError::Ssh(SshError::NotPermitted(
            DenyReason::NotAllowed,
        )));

        assert_eq!(f.kind, "notPermitted");
        assert_eq!(f.message, crate::egress::REFUSED);
    }

    #[test]
    fn port_zero_is_refused() {
        let err = resolve("192.0.2.10", 0).expect_err("port 0 is not a port");

        assert!(matches!(err, SshError::InvalidSetting(_)));
    }

    #[test]
    fn closing_an_unknown_connection_says_it_was_not_ssh() {
        let live = SshConnections::default();
        let prompts = Prompts::default();
        let dir = std::env::temp_dir().join(format!("serux-sshc-{}", std::process::id()));
        let sessions = DeviceSessions::new(dir);

        let was = close_ssh(&live, &prompts, &sessions, "com:demo").unwrap();

        assert!(!was);
    }

    fn challenge() -> HostKeyChallenge {
        HostKeyChallenge {
            kind: HostKeyKind::Unknown,
            host: "192.0.2.10".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:x".into(),
            recorded: vec![],
        }
    }

    #[test]
    fn a_prompt_for_one_connection_is_refused_when_that_connection_closes() {
        let prompts = Prompts::default();
        let (_, mut mine) = prompts.ask_host_key("ssh:a", &challenge());
        let (_, mut theirs) = prompts.ask_host_key("ssh:b", &challenge());

        prompts.cancel_connection("ssh:a");

        assert_eq!(mine.try_recv().unwrap(), HostKeyDecision::Reject);
        assert!(
            theirs.try_recv().is_err(),
            "the other connection still waits"
        );
    }
}
