//! The task that copies a link's received bytes into the session log
//! (T35a part 3, RL-05, RL-16, AC-51).
//!
//! It subscribes to the link on its own, so it never shares a loop with the task
//! that feeds the screen. A slow disk can delay the log but not the screen, and
//! a slow screen cannot make the log lose bytes. Bytes go to `DeviceSessions`,
//! whose `Recorder` queue is bounded and drops with a `log.gap` event when it is
//! full; this task only submits and flushes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serux_transport::{Batcher, ByteLink, LinkState};
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;

use crate::device_session::DeviceSessions;

/// How often queued bytes are written to disk.
pub const FLUSH_EVERY: Duration = Duration::from_millis(250);

/// Largest piece taken from the link in one go, so a burst is submitted in parts.
const TAKE_BYTES: usize = 256 * 1024;

/// What a pump needs to know about the connection it records.
#[derive(Clone)]
pub struct Target {
    pub sessions: Arc<DeviceSessions>,
    pub device: String,
    pub id: ConnectionId,
}

/// Run until `stop` is set or the link ends. The last bytes are submitted before
/// returning, so closing does not lose them. Flushing to disk is the caller's
/// last step (`DeviceSessions::close` flushes), not this task's.
pub async fn run(link: Arc<dyn ByteLink>, target: Target, stop: Arc<AtomicBool>) {
    let mut batcher = Batcher::new(link.subscribe());
    let mut since_flush = Duration::ZERO;
    let tick = Duration::from_millis(20);
    loop {
        let batch = batcher.take(TAKE_BYTES);
        if !batch.bytes.is_empty() {
            let ts = batch.first_ts.unwrap_or_else(OffsetDateTime::now_utc);
            target.sessions.record(
                &target.device,
                &target.id,
                Direction::Rx,
                ts,
                &WriteBytes::Plain(batch.bytes),
            );
        }
        // The sender of a real link outlives a pulled cable (the pump itself holds
        // the link), so `batch.closed` alone never fires. The link's own state is
        // the signal; one more pass above has already taken what was queued.
        if batch.closed || link.state() == LinkState::Closed || stop.load(Ordering::Relaxed) {
            return;
        }
        since_flush += tick;
        if since_flush >= FLUSH_EVERY {
            since_flush = Duration::ZERO;
            // A flush that fails is reported by the next close; the loop goes on,
            // because a full disk must not stop the bytes reaching the screen.
            let _ = target
                .sessions
                .flush(&target.device, OffsetDateTime::now_utc());
        }
        tokio::time::sleep(tick).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
    use serux_transport::mem_link::ConsoleMode;
    use serux_transport::MemLink;
    use serux_types::ids::DeviceId;
    use std::path::PathBuf;
    use time::macros::datetime;

    struct Home(PathBuf);
    impl Home {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-pump-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Home(p)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn device() -> DeviceSnapshot {
        DeviceSnapshot {
            id: DeviceId::new("thor-a").unwrap(),
            name: "Thor A".into(),
            model_no: None,
            software_version: None,
            tags: vec![],
        }
    }

    fn conn() -> ConnectionId {
        "com:com5".parse().unwrap()
    }

    /// A device session with COM5 registered, and the directory it made.
    fn opened(home: &Home) -> (Arc<DeviceSessions>, PathBuf) {
        let sessions = Arc::new(DeviceSessions::new(home.0.clone()));
        let dir = sessions
            .open(
                &device(),
                crate::device_session::NewConnection {
                    id: conn(),
                    display_name: "COM5".into(),
                    config: ConnectionConfig::Serial {
                        port: "COM5".into(),
                        baud: 115_200,
                        data_bits: 8,
                        parity: "none".into(),
                        stop_bits: "1".into(),
                        flow: "none".into(),
                    },
                },
                datetime!(2026-11-19 10:00:00 UTC),
            )
            .unwrap();
        (sessions, dir)
    }

    fn target(sessions: &Arc<DeviceSessions>) -> Target {
        Target {
            sessions: Arc::clone(sessions),
            device: "thor-a".into(),
            id: conn(),
        }
    }

    fn log_text(dir: &std::path::Path) -> String {
        std::fs::read_to_string(dir.join("conn-com-com5.jsonl")).unwrap_or_default()
    }

    #[tokio::test]
    async fn what_the_device_sends_reaches_the_connection_log() {
        let home = Home::new("reach");
        let (sessions, dir) = opened(&home);
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));
        let pump = tokio::spawn(run(link.clone(), target(&sessions), stop.clone()));
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.push_rx(b"login: ");
        tokio::time::sleep(Duration::from_millis(80)).await;
        stop.store(true, Ordering::Relaxed);
        pump.await.unwrap();
        sessions
            .close("thor-a", &conn(), datetime!(2026-11-19 10:01:00 UTC))
            .unwrap();

        assert!(log_text(&dir).contains("login: "));
    }

    #[tokio::test]
    async fn the_last_bytes_are_kept_when_the_pump_is_told_to_stop() {
        let home = Home::new("last");
        let (sessions, dir) = opened(&home);
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));
        let pump = tokio::spawn(run(link.clone(), target(&sessions), stop.clone()));
        tokio::time::sleep(Duration::from_millis(60)).await;

        // Bytes arrive and the stop flag is raised before the next look at the link.
        link.push_rx(b"last words");
        stop.store(true, Ordering::Relaxed);
        pump.await.unwrap();
        sessions
            .close("thor-a", &conn(), datetime!(2026-11-19 10:01:00 UTC))
            .unwrap();

        assert!(log_text(&dir).contains("last words"));
    }

    #[tokio::test]
    async fn the_pump_ends_by_itself_when_the_link_is_gone() {
        let home = Home::new("gone");
        let (sessions, _dir) = opened(&home);
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));
        let pump = tokio::spawn(run(link.clone(), target(&sessions), stop));
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.push_rx(b"before the cable went");
        link.disconnect();

        let ended = tokio::time::timeout(Duration::from_secs(2), pump).await;
        assert!(ended.is_ok(), "the pump must not outlive its link");
        sessions
            .close("thor-a", &conn(), datetime!(2026-11-19 10:01:00 UTC))
            .unwrap();
        assert!(
            log_text(&_dir).contains("before the cable went"),
            "bytes sent just before are kept"
        );
    }

    #[tokio::test]
    async fn bytes_are_flushed_to_disk_while_the_pump_runs() {
        let home = Home::new("flush");
        let (sessions, dir) = opened(&home);
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));
        let pump = tokio::spawn(run(link.clone(), target(&sessions), stop.clone()));
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.push_rx(b"boot ok");
        // No close, no stop: the periodic flush alone must put it on disk.
        tokio::time::sleep(FLUSH_EVERY + Duration::from_millis(400)).await;
        let on_disk = log_text(&dir).contains("boot ok");
        stop.store(true, Ordering::Relaxed);
        pump.await.unwrap();

        assert!(
            on_disk,
            "a crash after this point would still have the line"
        );
    }

    #[tokio::test]
    async fn a_pump_for_a_connection_that_is_not_open_loses_nothing_and_does_not_panic() {
        let home = Home::new("not-open");
        let sessions = Arc::new(DeviceSessions::new(home.0.clone()));
        let link = MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));
        let pump = tokio::spawn(run(link.clone(), target(&sessions), stop.clone()));
        tokio::time::sleep(Duration::from_millis(60)).await;

        link.push_rx(b"nobody is listening");
        tokio::time::sleep(Duration::from_millis(60)).await;
        stop.store(true, Ordering::Relaxed);

        assert!(pump.await.is_ok());
        assert!(sessions.is_idle());
    }
}
