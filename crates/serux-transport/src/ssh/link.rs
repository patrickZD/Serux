//! A shell on a remote host over one SSH connection (F-SSH-03, T29).
//!
//! One `SshLink` is one TCP connection with one session channel, on which a
//! PTY and a shell are requested. `ByteLink::write` is synchronous, so writes go
//! through a queue to one task that sends them, which keeps their order. A
//! second task reads the channel and broadcasts what arrives. Neither task waits
//! for a subscriber (RL-05): a slow one loses old chunks.
//!
//! Authentication here is a password and the host key is accepted without a
//! question. Both are placeholders that T30 and T31 replace, and `connect` is
//! not reachable from the application until then.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handler};
use russh::keys::PublicKeyOrCertificate;
use russh::ChannelMsg;
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc, Notify};

use super::error::SshError;
use crate::link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};

/// How long to wait for the TCP connection and the key exchange together.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// The terminal type asked for. xterm.js understands `xterm-256color` (F-TERM-01).
const TERM: &str = "xterm-256color";

/// What `SshLink::connect` needs. Authentication arrives with T30; until then a
/// password is the only method, and only tests build it.
#[derive(Clone, PartialEq, Eq)]
pub struct SshSettings {
    address: SocketAddr,
    user: String,
    password: String,
}

// A manual `Debug`, so a password can never reach a log through `{:?}` (RL-03).
impl std::fmt::Debug for SshSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshSettings")
            .field("address", &self.address)
            .field("user", &self.user)
            .field("password", &"<redacted>")
            .finish()
    }
}

impl SshSettings {
    pub fn password_for_tests(address: SocketAddr, user: &str, password: &str) -> Self {
        Self {
            address,
            user: user.to_owned(),
            password: password.to_owned(),
        }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

/// The client side of the connection. It decides nothing yet: T31 replaces the
/// host key check.
struct Client;

impl Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        _key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // TODO(T31, RL-07): verify against known_hosts and stop on a change.
        Ok(true)
    }
}

type Failure = Arc<Mutex<Option<SshError>>>;

pub struct SshLink {
    tx: broadcast::Sender<RxChunk>,
    /// Bytes to send, in order. `None` once the link is closed.
    outbox: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    resize: mpsc::UnboundedSender<(u16, u16)>,
    open: Arc<AtomicBool>,
    failure: Failure,
    stop: Arc<Notify>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Record why the link ended, once. The first reason wins, so a follow-up error
/// cannot hide the real cause.
fn fail(open: &AtomicBool, failure: &Failure, why: SshError) {
    let mut slot = lock(failure);
    if slot.is_none() {
        *slot = Some(why);
    }
    open.store(false, Ordering::SeqCst);
}

fn check_size(cols: u16, rows: u16) -> Result<(), SshError> {
    if cols == 0 || rows == 0 {
        return Err(SshError::InvalidSetting(format!(
            "a terminal of {cols} columns by {rows} rows has no size"
        )));
    }
    Ok(())
}

impl SshLink {
    /// Connect, authenticate, and start a shell on a PTY of `cols` by `rows`.
    pub async fn connect(
        settings: &SshSettings,
        cols: u16,
        rows: u16,
    ) -> Result<Arc<Self>, SshError> {
        check_size(cols, rows)?;
        let session = tokio::time::timeout(CONNECT_TIMEOUT, open_session(settings))
            .await
            .map_err(|_| SshError::TimedOut)??;
        let channel = session.channel_open_session().await.map_err(other)?;
        channel
            .request_pty(false, TERM, u32::from(cols), u32::from(rows), 0, 0, &[])
            .await
            .map_err(other)?;
        channel.request_shell(false).await.map_err(other)?;

        let (tx, _) = broadcast::channel(RX_CHANNEL_CAPACITY);
        let open = Arc::new(AtomicBool::new(true));
        let failure: Failure = Arc::new(Mutex::new(None));
        let stop = Arc::new(Notify::new());
        let (out_tx, out_rx) = mpsc::unbounded_channel();
        let (resize_tx, resize_rx) = mpsc::unbounded_channel();

        let (read_half, write_half) = channel.split();
        tokio::spawn(read_loop(
            read_half,
            tx.clone(),
            open.clone(),
            failure.clone(),
            stop.clone(),
        ));
        tokio::spawn(write_loop(
            write_half,
            out_rx,
            resize_rx,
            open.clone(),
            failure.clone(),
            stop.clone(),
            session,
        ));

        Ok(Arc::new(Self {
            tx,
            outbox: Mutex::new(Some(out_tx)),
            resize: resize_tx,
            open,
            failure,
            stop,
        }))
    }

    /// Tell the server the terminal changed size (a `window-change` request).
    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), SshError> {
        check_size(cols, rows)?;
        if !self.open.load(Ordering::SeqCst) {
            return Err(SshError::Disconnected);
        }
        self.resize
            .send((cols, rows))
            .map_err(|_| SshError::Disconnected)
    }

    /// End the connection. Safe to call twice.
    pub async fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
        // Dropping the sender ends the write task after it has sent what is queued.
        lock(&self.outbox).take();
        self.stop.notify_waiters();
    }

    /// Why the link closed on its own, if it did. `None` while open and after a
    /// normal `close`.
    pub fn failure(&self) -> Option<SshError> {
        lock(&self.failure).clone()
    }
}

fn other(e: russh::Error) -> SshError {
    SshError::Other(e.to_string())
}

async fn open_session(settings: &SshSettings) -> Result<client::Handle<Client>, SshError> {
    let config = Arc::new(client::Config {
        inactivity_timeout: None,
        ..Default::default()
    });
    let mut session = client::connect(config, settings.address, Client)
        .await
        .map_err(|e| match e {
            russh::Error::IO(io) => SshError::Unreachable(io.to_string()),
            other_error => SshError::Protocol(other_error.to_string()),
        })?;
    let result = session
        .authenticate_password(settings.user.clone(), settings.password.clone())
        .await
        .map_err(other)?;
    if !result.success() {
        return Err(SshError::AuthFailed);
    }
    Ok(session)
}

async fn read_loop(
    mut channel: russh::ChannelReadHalf,
    tx: broadcast::Sender<RxChunk>,
    open: Arc<AtomicBool>,
    failure: Failure,
    stop: Arc<Notify>,
) {
    loop {
        tokio::select! {
            () = stop.notified() => return,
            message = channel.wait() => match message {
                Some(ChannelMsg::Data { data }) => {
                    // `send` fails only with no subscriber, and never waits for one.
                    let _ = tx.send(RxChunk {
                        ts: OffsetDateTime::now_utc(),
                        bytes: Arc::from(&data[..]),
                    });
                }
                // stderr of a shell on a PTY is merged into stdout by the server;
                // an extended-data packet is treated the same way.
                Some(ChannelMsg::ExtendedData { data, .. }) => {
                    let _ = tx.send(RxChunk {
                        ts: OffsetDateTime::now_utc(),
                        bytes: Arc::from(&data[..]),
                    });
                }
                Some(ChannelMsg::Eof | ChannelMsg::Close) | None => {
                    fail(&open, &failure, SshError::Disconnected);
                    return;
                }
                Some(_) => {}
            },
        }
    }
}

async fn write_loop(
    channel: russh::ChannelWriteHalf<client::Msg>,
    mut outbox: mpsc::UnboundedReceiver<Vec<u8>>,
    mut resizes: mpsc::UnboundedReceiver<(u16, u16)>,
    open: Arc<AtomicBool>,
    failure: Failure,
    stop: Arc<Notify>,
    session: client::Handle<Client>,
) {
    loop {
        tokio::select! {
            () = stop.notified() => break,
            bytes = outbox.recv() => match bytes {
                Some(bytes) => {
                    if channel.data_bytes(bytes).await.is_err() {
                        fail(&open, &failure, SshError::Disconnected);
                        break;
                    }
                }
                // The sender was dropped by `close`: everything queued was sent.
                None => break,
            },
            size = resizes.recv() => {
                if let Some((cols, rows)) = size {
                    if channel.window_change(u32::from(cols), u32::from(rows), 0, 0).await.is_err() {
                        fail(&open, &failure, SshError::Disconnected);
                        break;
                    }
                }
            }
        }
    }
    let _ = channel.close().await;
    let _ = session
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await;
}

impl ByteLink for SshLink {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        if !self.open.load(Ordering::SeqCst) {
            return Err(LinkError::Closed);
        }
        // A secret goes on the wire like any other bytes. It is never put on the
        // receive side, so a subscriber cannot see it echoed (RL-03). The server's
        // own echo of it is the server's doing, and T15 handles that for passwords.
        let owned = bytes.as_slice().to_vec();
        match lock(&self.outbox).as_ref() {
            Some(sender) => sender.send(owned).map_err(|_| LinkError::Closed),
            None => Err(LinkError::Closed),
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.tx.subscribe()
    }

    fn state(&self) -> LinkState {
        if self.open.load(Ordering::SeqCst) {
            LinkState::Open
        } else {
            LinkState::Closed
        }
    }
}
