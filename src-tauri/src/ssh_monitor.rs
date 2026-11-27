//! Keeps an SSH connection honest about its state and lets the person reconnect
//! by hand (T35c, DESIGN.md 4.14.2, F-SSH-05, AC-59).
//!
//! The screen stream and the recording subscribe once to a `SwitchLink`
//! (T35b). A reconnect makes a new link and swaps it in, so neither restarts.
//!
//! Two rules this module is here to keep:
//!
//! - A dropped link is `disconnected` and stays so. Nothing here dials again on
//!   its own; only `reconnect`, called by a person, does.
//! - While disconnected, writes fail and are not queued, so a command typed
//!   during the gap does not run on the server later (same rule as serial).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serux_types::status::ConnectionStatus;

use crate::serial_monitor::{StatusChange, SwitchLink};
use crate::ssh_session::{ConnectError, Dialed};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How often the link is looked at. A dropped link is noticed within this long
/// of the transport reporting it; the transport's own keepalive is what finds a
/// silent server (F-SSH-05).
pub const SSH_POLL: Duration = Duration::from_millis(500);

/// What the monitor needs to know about the live link.
pub trait Observed: Send + Sync {
    fn status(&self) -> ConnectionStatus;
    fn reason(&self) -> Option<String>;
    fn close(&self);
    /// Tell the server the terminal changed size (a `window-change` request,
    /// F-SSH-03). A link that is down has nobody to tell, and says so.
    fn resize(&self, cols: u16, rows: u16) -> Result<(), String>;
    /// The link a command can be run on in an exec channel of its own (T137).
    /// A link that cannot run one, such as a fake, says `None`.
    fn exec_link(&self) -> Option<Arc<serux_transport::ssh::SshLink>> {
        None
    }
}

/// Opens a fresh connection. Called once per reconnect.
pub trait Redial: Send + Sync {
    fn redial(&self) -> RedialFuture;
}

pub type RedialFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Dialed, ConnectError>> + Send>>;

pub struct SshMonitor {
    switch: Arc<SwitchLink>,
    current: Mutex<Option<Arc<dyn Observed>>>,
    /// The size the window last reported (cols, rows). A reconnect opens a new
    /// PTY, which must start at this size and not at the size of the first open.
    size: Mutex<Option<(u16, u16)>>,
    last: Mutex<ConnectionStatus>,
    /// Set while a reconnect is running, so two clicks do not dial twice.
    dialing: AtomicBool,
    redial: Box<dyn Redial>,
}

impl SshMonitor {
    /// `link` is the connection that is open now and already the switch's inner link.
    pub fn new(switch: Arc<SwitchLink>, link: Arc<dyn Observed>, redial: Box<dyn Redial>) -> Self {
        Self {
            switch,
            current: Mutex::new(Some(link)),
            size: Mutex::new(None),
            last: Mutex::new(ConnectionStatus::Connected),
            dialing: AtomicBool::new(false),
            redial,
        }
    }

    /// One look at the link. Returns the new status when it changed.
    pub fn tick(&self) -> Option<StatusChange> {
        let (status, reason) = match lock(&self.current).as_ref() {
            Some(link) => (link.status(), link.reason()),
            None => (ConnectionStatus::Disconnected, None),
        };
        self.note(status, reason)
    }

    /// The window changed size. Remembered, so a later reconnect starts at the
    /// right size, and sent to the server if the link is up. A link that is down
    /// is not an error: the size is kept and applied on reconnect.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        if cols == 0 || rows == 0 {
            return Err("a terminal of zero size has no meaning".to_owned());
        }
        *lock(&self.size) = Some((cols, rows));
        let live = lock(&self.current).clone();
        match live {
            Some(link) if link.status() == ConnectionStatus::Connected => link.resize(cols, rows),
            _ => Ok(()),
        }
    }

    /// The link of the connection that is open now. After a reconnect it is the
    /// new one; while disconnected there is none, so no command goes out.
    pub fn exec_link(&self) -> Option<Arc<serux_transport::ssh::SshLink>> {
        if *lock(&self.last) != ConnectionStatus::Connected {
            return None;
        }
        lock(&self.current).as_ref().and_then(|l| l.exec_link())
    }

    /// The status right now, read from the link and not from the last poll, so a
    /// window that reloads between two polls is not told something stale.
    pub fn current(&self) -> StatusChange {
        match lock(&self.current).as_ref() {
            Some(link) => StatusChange {
                status: link.status(),
                reason: link.reason(),
            },
            None => StatusChange {
                status: ConnectionStatus::Disconnected,
                reason: None,
            },
        }
    }

    fn note(&self, status: ConnectionStatus, reason: Option<String>) -> Option<StatusChange> {
        let mut last = lock(&self.last);
        if *last == status {
            return None;
        }
        *last = status;
        Some(StatusChange { status, reason })
    }

    /// The person asked to reconnect. Only valid while disconnected.
    pub async fn reconnect(&self) -> Result<StatusChange, ConnectError> {
        if *lock(&self.last) != ConnectionStatus::Disconnected {
            return Err(ConnectError::Ssh(
                serux_transport::ssh::SshError::InvalidSetting(
                    "the connection is not disconnected".to_owned(),
                ),
            ));
        }
        if self.dialing.swap(true, Ordering::SeqCst) {
            return Err(ConnectError::Ssh(
                serux_transport::ssh::SshError::InvalidSetting(
                    "a reconnect is already running".to_owned(),
                ),
            ));
        }
        let result = self.redial.redial().await;
        self.dialing.store(false, Ordering::SeqCst);
        let dialed = result?;
        // The old link is finished; the new one takes its place under the same switch.
        if let Some(old) = lock(&self.current).replace(dialed.watch) {
            old.close();
        }
        self.switch.set_inner(Some(dialed.link));
        // A new PTY starts at whatever size the first open asked for.
        let size = *lock(&self.size);
        if let (Some((cols, rows)), Some(link)) = (size, lock(&self.current).clone()) {
            let _ = link.resize(cols, rows);
        }
        let change = self.note(ConnectionStatus::Connected, None);
        Ok(change.unwrap_or(StatusChange {
            status: ConnectionStatus::Connected,
            reason: None,
        }))
    }

    /// The person closed the connection.
    pub fn user_close(&self) {
        if let Some(link) = lock(&self.current).take() {
            link.close();
        }
        self.switch.set_inner(None);
        self.switch.close();
    }
}

/// Look at the link every `interval` until `stop` is set, calling `on_change`
/// for each change. The check itself is cheap, so it runs on the async runtime.
pub async fn run(
    monitor: Arc<SshMonitor>,
    interval: Duration,
    stop: Arc<AtomicBool>,
    on_change: impl Fn(StatusChange) + Send + 'static,
) {
    loop {
        tokio::time::sleep(interval).await;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(change) = monitor.tick() {
            on_change(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::mem_link::ConsoleMode;
    use serux_transport::ssh::SshError;
    use serux_transport::ByteLink;
    use serux_transport::{LinkState, MemLink};
    use serux_types::secret::WriteBytes;
    use std::sync::atomic::AtomicUsize;

    /// A link whose status the test controls.
    struct Fake {
        link: Arc<MemLink>,
        down: AtomicBool,
        closed: AtomicUsize,
        resizes: Mutex<Vec<(u16, u16)>>,
    }

    impl Fake {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                link: MemLink::new(ConsoleMode::Silent),
                down: AtomicBool::new(false),
                closed: AtomicUsize::new(0),
                resizes: Mutex::new(Vec::new()),
            })
        }
        fn drop_link(&self) {
            self.down.store(true, Ordering::SeqCst);
            self.link.disconnect();
        }
    }

    impl Observed for Fake {
        fn status(&self) -> ConnectionStatus {
            if self.down.load(Ordering::SeqCst) {
                ConnectionStatus::Disconnected
            } else {
                ConnectionStatus::Connected
            }
        }
        fn reason(&self) -> Option<String> {
            self.down
                .load(Ordering::SeqCst)
                .then(|| "the connection was closed".to_owned())
        }
        fn close(&self) {
            self.closed.fetch_add(1, Ordering::SeqCst);
            self.link.disconnect();
        }
        fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
            self.resizes.lock().unwrap().push((cols, rows));
            Ok(())
        }
    }

    /// Hands out the next prepared result, counting dials.
    struct Dialer {
        results: Mutex<Vec<Result<Arc<Fake>, ConnectError>>>,
        dials: Arc<AtomicUsize>,
    }

    impl Redial for Dialer {
        fn redial(&self) -> RedialFuture {
            self.dials.fetch_add(1, Ordering::SeqCst);
            let next = self
                .results
                .lock()
                .unwrap()
                .pop()
                .expect("a prepared result");
            Box::pin(async move {
                next.map(|f| Dialed {
                    link: Arc::clone(&f.link) as Arc<dyn ByteLink>,
                    watch: f as Arc<dyn Observed>,
                })
            })
        }
    }

    struct Setup {
        monitor: Arc<SshMonitor>,
        switch: Arc<SwitchLink>,
        first: Arc<Fake>,
        dials: Arc<AtomicUsize>,
    }

    fn setup(next: Vec<Result<Arc<Fake>, ConnectError>>) -> Setup {
        let first = Fake::new();
        let switch = SwitchLink::new();
        switch.set_inner(Some(Arc::clone(&first.link) as Arc<dyn ByteLink>));
        let dials = Arc::new(AtomicUsize::new(0));
        let monitor = Arc::new(SshMonitor::new(
            Arc::clone(&switch),
            Arc::clone(&first) as Arc<dyn Observed>,
            Box::new(Dialer {
                results: Mutex::new(next),
                dials: Arc::clone(&dials),
            }),
        ));
        Setup {
            monitor,
            switch,
            first,
            dials,
        }
    }

    #[tokio::test]
    async fn a_healthy_link_reports_no_change() {
        let s = setup(vec![]);

        assert_eq!(s.monitor.tick(), None);
        assert_eq!(s.monitor.tick(), None);
    }

    #[tokio::test]
    async fn a_dropped_link_is_reported_once_with_its_reason() {
        let s = setup(vec![]);

        s.first.drop_link();
        let change = s.monitor.tick().expect("a change");

        assert_eq!(change.status, ConnectionStatus::Disconnected);
        assert_eq!(change.reason.as_deref(), Some("the connection was closed"));
        assert_eq!(s.monitor.tick(), None, "reported once");
    }

    #[tokio::test]
    async fn the_current_status_is_readable_at_any_time_and_keeps_the_reason() {
        let s = setup(vec![]);
        assert_eq!(s.monitor.current().status, ConnectionStatus::Connected);

        s.first.drop_link();
        s.monitor.tick();

        // A window that reloads asks now, not when the change happened.
        let now = s.monitor.current();
        assert_eq!(now.status, ConnectionStatus::Disconnected);
        assert_eq!(now.reason.as_deref(), Some("the connection was closed"));
    }

    #[tokio::test]
    async fn the_current_status_does_not_wait_for_a_tick() {
        let s = setup(vec![]);

        s.first.drop_link();

        // No tick has run, but the question is about the link, so it is not stale.
        assert_eq!(s.monitor.current().status, ConnectionStatus::Disconnected);
    }

    #[tokio::test]
    async fn the_current_status_after_a_reconnect_has_no_old_reason() {
        let second = Fake::new();
        let s = setup(vec![Ok(Arc::clone(&second))]);
        s.first.drop_link();
        s.monitor.tick();
        s.monitor.reconnect().await.unwrap();

        let now = s.monitor.current();

        assert_eq!(now.status, ConnectionStatus::Connected);
        assert_eq!(now.reason, None);
    }

    #[tokio::test]
    async fn a_window_resize_reaches_the_live_link_as_a_window_change() {
        let s = setup(vec![]);

        s.monitor.resize(120, 40).unwrap();

        assert_eq!(*s.first.resizes.lock().unwrap(), vec![(120, 40)]);
    }

    #[tokio::test]
    async fn a_zero_size_is_refused_and_not_sent() {
        let s = setup(vec![]);

        assert!(s.monitor.resize(0, 24).is_err());
        assert!(s.monitor.resize(80, 0).is_err());

        assert!(s.first.resizes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_resize_while_the_link_is_down_is_kept_not_lost_and_not_an_error() {
        let second = Fake::new();
        let s = setup(vec![Ok(Arc::clone(&second))]);
        s.first.drop_link();
        s.monitor.tick();

        assert!(s.monitor.resize(132, 50).is_ok());
        assert!(
            s.first.resizes.lock().unwrap().is_empty(),
            "nothing is sent to a dead link"
        );
        s.monitor.reconnect().await.unwrap();

        assert_eq!(
            *second.resizes.lock().unwrap(),
            vec![(132, 50)],
            "the new PTY starts at the size the window has now"
        );
    }

    #[tokio::test]
    async fn a_reconnect_with_no_resize_ever_sent_does_not_invent_one() {
        let second = Fake::new();
        let s = setup(vec![Ok(Arc::clone(&second))]);
        s.first.drop_link();
        s.monitor.tick();

        s.monitor.reconnect().await.unwrap();

        assert!(second.resizes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_last_size_wins_after_several_resizes() {
        let second = Fake::new();
        let s = setup(vec![Ok(Arc::clone(&second))]);
        s.monitor.resize(100, 30).unwrap();
        s.first.drop_link();
        s.monitor.tick();
        s.monitor.resize(90, 28).unwrap();
        s.monitor.resize(110, 35).unwrap();

        s.monitor.reconnect().await.unwrap();

        assert_eq!(*second.resizes.lock().unwrap(), vec![(110, 35)]);
    }

    #[tokio::test]
    async fn a_dropped_link_is_never_redialled_by_itself() {
        let s = setup(vec![]);

        s.first.drop_link();
        for _ in 0..5 {
            s.monitor.tick();
        }

        assert_eq!(
            s.dials.load(Ordering::SeqCst),
            0,
            "F-SSH-05: no auto reconnect"
        );
    }

    #[tokio::test]
    async fn the_status_is_never_reconnecting() {
        let s = setup(vec![]);
        s.first.drop_link();

        let change = s.monitor.tick().unwrap();

        assert_ne!(change.status, ConnectionStatus::Reconnecting);
    }

    #[tokio::test]
    async fn a_manual_reconnect_swaps_in_the_new_link_under_the_same_switch() {
        let second = Fake::new();
        let s = setup(vec![Ok(Arc::clone(&second))]);
        let mut rx = s.switch.subscribe();
        s.first.drop_link();
        s.monitor.tick();

        let change = s.monitor.reconnect().await.unwrap();
        second.link.push_rx(b"welcome back");

        assert_eq!(change.status, ConnectionStatus::Connected);
        assert_eq!(s.dials.load(Ordering::SeqCst), 1);
        let chunk = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("bytes arrive")
            .expect("open");
        assert_eq!(&*chunk.bytes, b"welcome back");
        assert!(s.switch.write(WriteBytes::Plain(b"x".to_vec())).is_ok());
        assert_eq!(
            s.first.closed.load(Ordering::SeqCst),
            1,
            "the old link is released"
        );
    }

    #[tokio::test]
    async fn writes_fail_while_disconnected_and_are_not_queued() {
        let s = setup(vec![]);
        s.first.drop_link();
        s.monitor.tick();

        let result = s.switch.write(WriteBytes::Plain(b"rm -rf /".to_vec()));

        assert!(result.is_err());
    }

    #[tokio::test]
    async fn a_failed_reconnect_leaves_it_disconnected_and_allows_another_try() {
        let second = Fake::new();
        let s = setup(vec![
            Ok(Arc::clone(&second)),
            Err(ConnectError::Ssh(SshError::HostKeyChanged)),
        ]);
        s.first.drop_link();
        s.monitor.tick();

        let first_try = s.monitor.reconnect().await;
        assert!(matches!(
            first_try,
            Err(ConnectError::Ssh(SshError::HostKeyChanged))
        ));
        assert_eq!(
            s.monitor.tick(),
            None,
            "still disconnected, nothing new to say"
        );

        let second_try = s.monitor.reconnect().await.unwrap();
        assert_eq!(second_try.status, ConnectionStatus::Connected);
        assert_eq!(s.dials.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn reconnect_is_refused_while_the_link_is_up() {
        let s = setup(vec![]);

        let result = s.monitor.reconnect().await;

        assert!(result.is_err());
        assert_eq!(s.dials.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn closing_releases_the_link_and_ends_the_switch() {
        let s = setup(vec![]);

        s.monitor.user_close();

        assert_eq!(s.first.closed.load(Ordering::SeqCst), 1);
        assert_eq!(s.switch.state(), LinkState::Closed);
    }

    #[tokio::test]
    async fn run_reports_the_drop_and_stops_when_told() {
        let s = setup(vec![]);
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let task = tokio::spawn(run(
            Arc::clone(&s.monitor),
            Duration::from_millis(5),
            Arc::clone(&stop),
            {
                let seen = Arc::clone(&seen);
                move |c| seen.lock().unwrap().push(c.status)
            },
        ));

        s.first.drop_link();
        tokio::time::sleep(Duration::from_millis(100)).await;
        stop.store(true, Ordering::Relaxed);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("the loop ends")
            .expect("no panic");

        assert_eq!(*seen.lock().unwrap(), vec![ConnectionStatus::Disconnected]);
    }
}
