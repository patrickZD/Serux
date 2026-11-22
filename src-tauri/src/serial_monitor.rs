//! Keeps a serial connection alive across unplug and replug, and drives Break
//! (T35b, F-DEV-04, F-SER-08, AC-53).
//!
//! The screen stream and the recording each subscribe to one link for the life of
//! the connection. A replug makes a new `SerialLink`, so what they hold is a
//! `SwitchLink`: a link of its own whose inner link is swapped under it. It stays
//! `Open` until the user closes the connection, so neither task ends at a
//! pulled cable and neither has to be restarted after a replug.
//!
//! `Monitor` joins `Supervisor` (the decisions, T28) to a `SwitchLink`. `run`
//! calls `Monitor::tick` every `HOTPLUG_POLL` off the async runtime, because
//! listing and opening ports can block on the driver.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serux_transport::serial::hotplug::ConnState;
use serux_transport::serial::supervisor::{Opener, PortLister, Supervisor};
use serux_transport::serial::SerialLink;
use serux_transport::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};
use serux_types::secret::WriteBytes;
use serux_types::status::ConnectionStatus;
use tokio::sync::broadcast;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long the forwarder waits for a chunk before it checks whether the inner
/// link has closed. A closed link keeps its sender alive, so waiting for the
/// channel to end would never finish.
const FORWARD_POLL: Duration = Duration::from_millis(50);

/// A link whose inner link can be replaced. Received bytes of every inner link
/// arrive on this link's own channel, in the order they were read.
pub struct SwitchLink {
    tx: broadcast::Sender<RxChunk>,
    inner: Mutex<Option<Arc<dyn ByteLink>>>,
    /// Bumped on every swap and on close, so a forwarder of an older inner link
    /// can tell it is no longer the current one.
    generation: AtomicU64,
    closed: AtomicBool,
}

impl SwitchLink {
    pub fn new() -> Arc<Self> {
        let (tx, _) = broadcast::channel(RX_CHANNEL_CAPACITY);
        Arc::new(Self {
            tx,
            inner: Mutex::new(None),
            generation: AtomicU64::new(0),
            closed: AtomicBool::new(false),
        })
    }

    /// Use `link` from now on, or nothing while the port is away. The previous
    /// inner link keeps being forwarded until its own bytes run out, so the last
    /// bytes before a cable was pulled are not lost.
    pub fn set_inner(self: &Arc<Self>, link: Option<Arc<dyn ByteLink>>) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *lock(&self.inner) = link.clone();
        if let Some(link) = link {
            let this = Arc::clone(self);
            // The receiver is made here, before the task starts, so no byte read
            // between the swap and the first poll is missed.
            let rx = link.subscribe();
            tauri::async_runtime::spawn(forward(this, link, rx, generation));
        }
    }

    /// End the connection. Nothing is written or forwarded after this.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
        *lock(&self.inner) = None;
    }
}

async fn forward(
    this: Arc<SwitchLink>,
    link: Arc<dyn ByteLink>,
    mut rx: broadcast::Receiver<RxChunk>,
    generation: u64,
) {
    loop {
        match tokio::time::timeout(FORWARD_POLL, rx.recv()).await {
            Ok(Ok(chunk)) => {
                // No receiver is fine: the screen may not be attached yet.
                let _ = this.tx.send(chunk);
            }
            // A slow consumer already lost these; the switch is not the place to wait.
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(broadcast::error::RecvError::Closed)) => return,
            Err(_) => {
                if link.state() == LinkState::Closed {
                    drain(&mut rx, &this.tx);
                    return;
                }
                if this.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
            }
        }
    }
}

/// Pass on what the read thread queued between the last wait and its stop. Without
/// this, bytes that arrive in that window are lost with the old link.
fn drain(rx: &mut broadcast::Receiver<RxChunk>, tx: &broadcast::Sender<RxChunk>) {
    while let Ok(chunk) = rx.try_recv() {
        let _ = tx.send(chunk);
    }
}

impl ByteLink for SwitchLink {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(LinkError::Closed);
        }
        // Cloned out of the lock: a write can block on the driver.
        let inner = lock(&self.inner).clone();
        match inner {
            Some(link) => link.write(bytes),
            // The port is away. The bytes are not queued for later: a command
            // typed now must not run on a board the user cannot see.
            None => Err(LinkError::Closed),
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.tx.subscribe()
    }

    fn state(&self) -> LinkState {
        if self.closed.load(Ordering::SeqCst) {
            LinkState::Closed
        } else {
            LinkState::Open
        }
    }
}

/// A link that can hold the line in break (F-SER-08) and be closed.
pub trait Breakable {
    fn send_break(&self) -> Result<(), String>;
    /// Release the port now, so a new open of the same port does not find it busy.
    fn close_port(&self);
}

impl Breakable for SerialLink {
    fn send_break(&self) -> Result<(), String> {
        SerialLink::send_break(self).map_err(|e| e.to_string())
    }
    fn close_port(&self) {
        self.close();
    }
}

/// A change of connection status, to record and to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusChange {
    pub status: ConnectionStatus,
    pub reason: Option<String>,
}

fn status_of(state: &ConnState) -> StatusChange {
    match state {
        ConnState::Connected => StatusChange {
            status: ConnectionStatus::Connected,
            reason: None,
        },
        ConnState::Reconnecting => StatusChange {
            status: ConnectionStatus::Reconnecting,
            reason: Some("the port was unplugged".to_owned()),
        },
        ConnState::Disconnected => StatusChange {
            status: ConnectionStatus::Disconnected,
            reason: None,
        },
        ConnState::Error(why) => StatusChange {
            status: ConnectionStatus::Error,
            reason: Some(why.clone()),
        },
    }
}

/// What the commands and the polling loop need from a monitored connection.
pub trait Supervised: Send + Sync {
    /// One poll. Returns the new status when it changed since the last call.
    fn tick(&self) -> Option<StatusChange>;
    /// The status as of the last poll, for a window that asks after the fact.
    fn current(&self) -> StatusChange;
    fn send_break(&self) -> Result<(), String>;
    /// The user closed the connection: no replug brings it back.
    fn user_close(&self);
}

pub struct Monitor<L: PortLister, O: Opener>
where
    O::Link: ByteLink + 'static,
{
    supervisor: Mutex<Supervisor<L, O>>,
    switch: Arc<SwitchLink>,
    /// The inner link given to the switch last, to notice a replug.
    current: Mutex<Option<Arc<O::Link>>>,
    last: Mutex<StatusChange>,
}

impl<L: PortLister, O: Opener> Monitor<L, O>
where
    O::Link: ByteLink + 'static,
{
    /// `supervisor` holds a connection that is open now; `switch` already has
    /// that link set as its inner link.
    pub fn new(supervisor: Supervisor<L, O>, switch: Arc<SwitchLink>) -> Self {
        let current = supervisor.link();
        let last = status_of(supervisor.state());
        Self {
            supervisor: Mutex::new(supervisor),
            switch,
            current: Mutex::new(current),
            last: Mutex::new(last),
        }
    }

    fn follow(&self, now: Option<Arc<O::Link>>) {
        let mut current = lock(&self.current);
        let same = match (&*current, &now) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let as_link = now.clone().map(|l| -> Arc<dyn ByteLink> { l });
        self.switch.set_inner(as_link);
        *current = now;
    }

    fn changed(&self, state: &ConnState) -> Option<StatusChange> {
        let now = status_of(state);
        let mut last = lock(&self.last);
        if *last == now {
            return None;
        }
        *last = now.clone();
        Some(now)
    }
}

impl<L, O> Supervised for Monitor<L, O>
where
    L: PortLister + Send,
    O: Opener + Send,
    O::Link: ByteLink + Breakable + Send + Sync + 'static,
{
    fn tick(&self) -> Option<StatusChange> {
        let (link, state) = {
            let mut sup = lock(&self.supervisor);
            sup.tick();
            (sup.link(), sup.state().clone())
        };
        self.follow(link);
        self.changed(&state)
    }

    fn current(&self) -> StatusChange {
        lock(&self.last).clone()
    }

    fn send_break(&self) -> Result<(), String> {
        // The lock is released before the 250 ms hold.
        let link = lock(&self.supervisor).link();
        match link {
            Some(link) => link.send_break(),
            None => Err("the port is not connected".to_owned()),
        }
    }

    fn user_close(&self) {
        // The port is released here, not left to the last `Arc` going away: the
        // forwarder may hold the link for one more poll.
        let current = lock(&self.current).take();
        if let Some(link) = current {
            link.close_port();
        }
        lock(&self.supervisor).user_close();
        self.switch.set_inner(None);
        self.switch.close();
    }
}

/// Poll `monitor` every `interval` until `stop` is set, calling `on_change` for
/// each status change. Each poll runs off the async runtime.
pub async fn run(
    monitor: Arc<dyn Supervised>,
    interval: Duration,
    stop: Arc<AtomicBool>,
    on_change: impl Fn(StatusChange) + Send + 'static,
) {
    loop {
        tokio::time::sleep(interval).await;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let polled = Arc::clone(&monitor);
        let change = tauri::async_runtime::spawn_blocking(move || polled.tick())
            .await
            .ok()
            .flatten();
        // A poll that finished after the user closed must not announce a change.
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(change) = change {
            on_change(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::mem_link::ConsoleMode;
    use serux_transport::serial::enumerate::{PortInfo, PortKind, UsbDetails};
    use serux_transport::serial::hotplug::Reopener;
    use serux_transport::serial::identity::UsbIdentity;
    use serux_transport::serial::supervisor::LinkProbe;
    use serux_transport::serial::{SerialError, SerialSettings};
    use serux_transport::MemLink;
    use std::sync::atomic::AtomicUsize;

    fn usb(name: &str, serial: &str) -> PortInfo {
        PortInfo {
            name: name.into(),
            kind: PortKind::Usb(UsbDetails {
                identity: UsbIdentity {
                    vid: 0x1A86,
                    pid: 0x7523,
                    serial_number: Some(serial.into()),
                    interface: None,
                },
                manufacturer: None,
                product: None,
            }),
        }
    }

    /// A port made of a `MemLink`, with a count of breaks.
    struct FakePort {
        link: Arc<MemLink>,
        breaks: AtomicUsize,
    }

    impl FakePort {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                link: MemLink::new(ConsoleMode::Silent),
                breaks: AtomicUsize::new(0),
            })
        }
    }

    impl ByteLink for FakePort {
        fn write(&self, b: WriteBytes) -> Result<(), LinkError> {
            self.link.write(b)
        }
        fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
            self.link.subscribe()
        }
        fn state(&self) -> LinkState {
            self.link.state()
        }
    }

    impl LinkProbe for FakePort {
        fn is_open(&self) -> bool {
            self.link.state() == LinkState::Open
        }
    }

    impl Breakable for FakePort {
        fn send_break(&self) -> Result<(), String> {
            self.breaks.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn close_port(&self) {
            self.link.disconnect();
        }
    }

    /// Ports the system lists, and every fake port opened so far. Shared between
    /// the lister and the opener, so a test can unplug and replug.
    #[derive(Default)]
    struct World {
        ports: Mutex<Vec<PortInfo>>,
        opened: Mutex<Vec<Arc<FakePort>>>,
    }

    #[derive(Clone)]
    struct Fake(Arc<World>);

    impl PortLister for Fake {
        fn list(&self) -> Result<Vec<PortInfo>, SerialError> {
            Ok(lock(&self.0.ports).clone())
        }
    }

    impl Opener for Fake {
        type Link = FakePort;
        fn open(&self, _s: &SerialSettings) -> Result<Arc<FakePort>, SerialError> {
            let port = FakePort::new();
            lock(&self.0.opened).push(Arc::clone(&port));
            Ok(port)
        }
    }

    struct Setup {
        monitor: Monitor<Fake, Fake>,
        switch: Arc<SwitchLink>,
        world: Arc<World>,
    }

    fn setup() -> Setup {
        let world = Arc::new(World::default());
        *lock(&world.ports) = vec![usb("COM5", "A50285BI")];
        let fake = Fake(Arc::clone(&world));
        let settings = SerialSettings::with_baud("COM5", 115_200);
        let first = fake.open(&settings).unwrap();
        let fingerprint = usb("x", "A50285BI").fingerprint();
        let switch = SwitchLink::new();
        switch.set_inner(Some(Arc::clone(&first) as Arc<dyn ByteLink>));
        let supervisor = Supervisor::new(
            fake.clone(),
            fake,
            settings,
            Reopener::new(fingerprint, true),
            first,
        );
        Setup {
            monitor: Monitor::new(supervisor, Arc::clone(&switch)),
            switch,
            world,
        }
    }

    fn unplug(s: &Setup) {
        lock(&s.world.ports).clear();
        for p in lock(&s.world.opened).iter() {
            p.link.disconnect();
        }
    }

    async fn next_bytes(rx: &mut broadcast::Receiver<RxChunk>) -> Vec<u8> {
        let chunk = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("bytes arrive in time")
            .expect("the channel is open");
        chunk.bytes.to_vec()
    }

    #[tokio::test]
    async fn bytes_of_the_first_link_reach_a_subscriber_of_the_switch() {
        let s = setup();
        let mut rx = s.switch.subscribe();

        lock(&s.world.opened)[0].link.push_rx(b"boot");

        assert_eq!(next_bytes(&mut rx).await, b"boot");
    }

    #[tokio::test]
    async fn the_switch_stays_open_through_an_unplug_so_its_readers_keep_running() {
        let s = setup();

        unplug(&s);
        assert_eq!(
            s.monitor.tick(),
            Some(StatusChange {
                status: ConnectionStatus::Reconnecting,
                reason: Some("the port was unplugged".into()),
            })
        );

        assert_eq!(s.switch.state(), LinkState::Open);
        assert_eq!(
            s.switch.write(WriteBytes::Plain(b"x".to_vec())),
            Err(LinkError::Closed),
            "nothing is queued for a port that is away"
        );
    }

    #[tokio::test]
    async fn after_a_replug_the_same_subscriber_receives_the_new_links_bytes() {
        let s = setup();
        let mut rx = s.switch.subscribe();
        unplug(&s);
        s.monitor.tick();

        *lock(&s.world.ports) = vec![usb("COM7", "A50285BI")];
        let change = s.monitor.tick();
        lock(&s.world.opened)[1].link.push_rx(b"back");

        assert_eq!(change.map(|c| c.status), Some(ConnectionStatus::Connected));
        assert_eq!(next_bytes(&mut rx).await, b"back");
        assert!(s.switch.write(WriteBytes::Plain(b"x".to_vec())).is_ok());
    }

    #[tokio::test]
    async fn a_quiet_poll_reports_no_change() {
        let s = setup();

        assert_eq!(s.monitor.tick(), None);
        assert_eq!(s.monitor.tick(), None);
    }

    #[tokio::test]
    async fn waiting_for_the_adapter_reports_the_loss_once() {
        let s = setup();
        unplug(&s);

        assert!(s.monitor.tick().is_some());
        assert_eq!(s.monitor.tick(), None);
        assert_eq!(s.monitor.tick(), None);
    }

    #[tokio::test]
    async fn the_current_status_is_readable_and_follows_the_port() {
        let s = setup();
        assert_eq!(s.monitor.current().status, ConnectionStatus::Connected);

        unplug(&s);
        s.monitor.tick();

        let now = s.monitor.current();
        assert_eq!(now.status, ConnectionStatus::Reconnecting);
        assert_eq!(now.reason.as_deref(), Some("the port was unplugged"));
    }

    #[test]
    fn drain_passes_on_every_chunk_still_queued() {
        let (from, _keep) = broadcast::channel::<RxChunk>(8);
        let (to, mut out) = broadcast::channel::<RxChunk>(8);
        let mut rx = from.subscribe();
        for bytes in [&b"one"[..], b"two"] {
            from.send(RxChunk {
                ts: time::OffsetDateTime::UNIX_EPOCH,
                bytes: Arc::from(bytes),
            })
            .unwrap();
        }

        drain(&mut rx, &to);

        assert_eq!(&*out.try_recv().unwrap().bytes, b"one");
        assert_eq!(&*out.try_recv().unwrap().bytes, b"two");
        assert!(out.try_recv().is_err());
    }

    #[tokio::test]
    async fn the_forwarder_ends_after_the_inner_link_closes() {
        let port = FakePort::new();
        let switch = SwitchLink::new();
        let inner: Arc<dyn ByteLink> = Arc::clone(&port) as Arc<dyn ByteLink>;
        let queued = inner.subscribe();
        let task = tokio::spawn(forward(Arc::clone(&switch), inner, queued, 0));

        port.link.disconnect();

        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("the forwarder stops once its link is closed")
            .expect("no panic");
    }

    #[tokio::test]
    async fn break_goes_to_the_current_port_and_fails_while_it_is_away() {
        let s = setup();
        assert_eq!(s.monitor.send_break(), Ok(()));
        assert_eq!(lock(&s.world.opened)[0].breaks.load(Ordering::SeqCst), 1);

        unplug(&s);
        s.monitor.tick();

        assert!(s.monitor.send_break().is_err());
    }

    #[tokio::test]
    async fn a_user_close_ends_the_switch_and_a_replug_does_not_bring_it_back() {
        let s = setup();

        s.monitor.user_close();
        *lock(&s.world.ports) = vec![usb("COM7", "A50285BI")];
        s.monitor.tick();

        assert_eq!(s.switch.state(), LinkState::Closed);
        assert_eq!(
            lock(&s.world.opened)[0].link.state(),
            LinkState::Closed,
            "the port is released when the user closes"
        );
        assert_eq!(
            lock(&s.world.opened).len(),
            1,
            "no reopen after a user close"
        );
        assert!(s.switch.write(WriteBytes::Plain(b"x".to_vec())).is_err());
    }

    #[tokio::test]
    async fn run_reports_each_change_and_stops_when_told() {
        let s = setup();
        let monitor: Arc<dyn Supervised> = Arc::new(s.monitor);
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let task = tokio::spawn(run(
            Arc::clone(&monitor),
            Duration::from_millis(5),
            Arc::clone(&stop),
            {
                let seen = Arc::clone(&seen);
                move |c| lock(&seen).push(c.status)
            },
        ));

        // Wait for each change instead of sleeping a fixed time: a busy machine
        // (the whole workspace testing at once) can starve the 5 ms poll.
        let wait_for = |want: ConnectionStatus| {
            let seen = Arc::clone(&seen);
            async move {
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                while !lock(&seen).contains(&want) && std::time::Instant::now() < deadline {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
        };
        lock(&s.world.ports).clear();
        for p in lock(&s.world.opened).iter() {
            p.link.disconnect();
        }
        wait_for(ConnectionStatus::Reconnecting).await;
        *lock(&s.world.ports) = vec![usb("COM7", "A50285BI")];
        wait_for(ConnectionStatus::Connected).await;
        stop.store(true, Ordering::Relaxed);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("the loop ends")
            .expect("no panic");

        assert_eq!(
            *lock(&seen),
            vec![ConnectionStatus::Reconnecting, ConnectionStatus::Connected]
        );
    }
}
