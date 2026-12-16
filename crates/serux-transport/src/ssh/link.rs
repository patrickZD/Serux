//! A shell on a remote host over one SSH connection (F-SSH-03, T29).
//!
//! One `SshLink` is one TCP connection with one session channel, on which a
//! PTY and a shell are requested. `ByteLink::write` is synchronous, so writes go
//! through a queue to one task that sends them, which keeps their order. A
//! second task reads the channel and broadcasts what arrives. Neither task waits
//! for a subscriber (RL-05): a slow one loses old chunks.
//!
//! Authentication is in `auth.rs` (T30), host key checking in `host_key.rs`
//! (T31). The host key is checked first, so no credential is sent to a server the
//! FAE has not accepted.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, ChannelOpenHandle, Handler, Msg, Session};
use russh::keys::PublicKeyOrCertificate;
use russh::{Channel, ChannelMsg};
use serux_types::secret::WriteBytes;
use serux_types::status::ConnectionStatus;
use time::OffsetDateTime;
use tokio::sync::{broadcast, mpsc, Notify};

use super::auth::{authenticate, SshAuth};
use super::egress::EgressGuard;
use super::error::SshError;
use super::forwarding::refuse;
use super::host_key::HostKeys;
use super::keepalive::SshKeepalive;
use super::pause::Pause;
use crate::link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};

/// How long to wait for the TCP connection and the key exchange together.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// The terminal type asked for. xterm.js understands `xterm-256color` (F-TERM-01).
const TERM: &str = "xterm-256color";

/// What `SshLink::connect` needs. `SshAuth` has a redacting `Debug`, so the
/// derived one here cannot leak a credential (RL-03).
#[derive(Clone, Debug)]
pub struct SshSettings {
    egress: EgressGuard,
    address: SocketAddr,
    user: String,
    auth: SshAuth,
    host_keys: HostKeys,
    keepalive: SshKeepalive,
    connect_timeout: Duration,
}

impl SshSettings {
    /// `host_keys` is required: there is no way to connect without a host key
    /// check, so no caller can skip it by forgetting (RL-07). The host recorded
    /// in `known_hosts` is the IP of `address`.
    pub fn new(
        address: SocketAddr,
        user: &str,
        auth: SshAuth,
        host_keys: HostKeys,
        egress: EgressGuard,
    ) -> Self {
        Self {
            egress,
            address,
            user: user.to_owned(),
            auth,
            host_keys,
            keepalive: SshKeepalive::default(),
            connect_timeout: CONNECT_TIMEOUT,
        }
    }

    /// Replace the default keepalive (F-SSH-05).
    #[must_use]
    pub fn with_keepalive(mut self, keepalive: SshKeepalive) -> Self {
        self.keepalive = keepalive;
        self
    }

    /// Replace the network phase limit (default 15 s). The time the person spends
    /// answering the host key question does not count against it.
    #[must_use]
    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

/// The client side of the connection. It asks `HostKeys` about the server key
/// during the key exchange, before any authentication request is sent.
pub(super) struct Client {
    host_keys: HostKeys,
    host: String,
    port: u16,
    /// Why the key was refused, so `connect` reports it and not the library's
    /// generic "unknown server key".
    refusal: Arc<Mutex<Option<SshError>>>,
    /// The host key question is the person's time, not the network's.
    pause: Pause,
}

impl Handler for Client {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // A certificate is not a key the FAE can compare with a known_hosts line.
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            *lock(&self.refusal) = Some(SshError::Protocol(
                "host certificates are not supported".to_owned(),
            ));
            return Ok(false);
        };
        let asked = self.host_keys.verify(&self.host, self.port, key);
        match self.pause.during(asked).await {
            Ok(()) => Ok(true),
            Err(why) => {
                *lock(&self.refusal) = Some(why);
                Ok(false)
            }
        }
    }

    // F-SSH-06: Serux never asks for forwarding, X11 or an agent, so a server
    // that opens one of these channels is refused. `russh` accepts them by
    // default. See `forwarding.rs`.
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        _channel: Channel<Msg>,
        _connected_address: &str,
        _connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    async fn server_channel_open_forwarded_streamlocal(
        &mut self,
        _channel: Channel<Msg>,
        _socket_path: &str,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        _channel: Channel<Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    async fn server_channel_open_direct_tcpip(
        &mut self,
        _channel: Channel<Msg>,
        _host_to_connect: &str,
        _port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    async fn server_channel_open_direct_streamlocal(
        &mut self,
        _channel: Channel<Msg>,
        _socket_path: &str,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
    }

    // Serux opens its own session channel; a server opening one towards the
    // client would only be a second shell.
    async fn server_channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        refuse(reply).await;
        Ok(())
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
    /// Kept so `exec` can open a channel next to the shell (T127).
    session: Arc<client::Handle<Client>>,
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
        // Before anything is sent: a refused target gets no connection, no key
        // exchange and so no credential (RL-13, RL-24). The address checked is the
        // one that will be connected to, not the name the person typed.
        let target = serux_network::Target::new(
            &settings.address.ip().to_string(),
            settings.address.port(),
            serux_network::Purpose::Ssh,
        );
        if let serux_network::Verdict::Deny(why) = settings.egress.verdict(&target) {
            return Err(SshError::NotPermitted(why));
        }
        let pause = Pause::default();
        let session = pause
            .run(
                settings.connect_timeout,
                open_session(settings, pause.clone()),
            )
            .await
            .ok_or(SshError::TimedOut)??;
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

        let session = Arc::new(session);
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
            session.clone(),
        ));

        Ok(Arc::new(Self {
            tx,
            outbox: Mutex::new(Some(out_tx)),
            resize: resize_tx,
            open,
            failure,
            stop,
            session,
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

    pub(super) fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    pub(super) fn session_handle(&self) -> &client::Handle<Client> {
        &self.session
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

    /// What to show for this connection (F-DEV-03). An SSH link is `Connected`
    /// until it ends, then `Disconnected`, whether the user closed it or the
    /// server went away. It is never `Reconnecting`: reconnecting is a person's
    /// decision (F-SSH-05).
    pub fn status(&self) -> ConnectionStatus {
        if self.open.load(Ordering::SeqCst) {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        }
    }

    /// The user-facing reason for a `Disconnected` status, for the banner and
    /// the `connection.state` event. `None` while connected and after a normal
    /// close. It never holds a credential or a key.
    pub fn status_reason(&self) -> Option<String> {
        self.failure().map(|why| why.to_string())
    }
}

fn other(e: russh::Error) -> SshError {
    SshError::Other(e.to_string())
}

async fn open_session(
    settings: &SshSettings,
    pause: Pause,
) -> Result<client::Handle<Client>, SshError> {
    let config = Arc::new(client::Config {
        inactivity_timeout: None,
        // Probe a silent server and close after `max_missed` unanswered probes.
        // `russh` closes when the count exceeds `keepalive_max`, so the
        // allowance is one less than the number of probes that may go unanswered.
        keepalive_interval: Some(settings.keepalive.interval()),
        keepalive_max: settings.keepalive.max_missed().saturating_sub(1),
        ..Default::default()
    });
    let refusal = Arc::new(Mutex::new(None));
    let handler = Client {
        host_keys: settings.host_keys.clone(),
        host: settings.address.ip().to_string(),
        port: settings.address.port(),
        refusal: refusal.clone(),
        pause,
    };
    let mut session = client::connect(config, settings.address, handler)
        .await
        .map_err(|e| {
            // A refused host key makes the library fail with a generic error;
            // the stored reason is the true one.
            if let Some(why) = lock(&refusal).take() {
                return why;
            }
            match e {
                russh::Error::IO(io) => SshError::Unreachable(io.to_string()),
                other_error => SshError::Protocol(other_error.to_string()),
            }
        })?;
    authenticate(&mut session, &settings.user, &settings.auth).await?;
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
    session: Arc<client::Handle<Client>>,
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
