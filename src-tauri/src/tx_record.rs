//! Record what the person sends to a device (T109, RL-16).
//!
//! `recording_pump` only sees what the device sends back. Everything sent the
//! other way (typed keys, a paste, anything that writes to the link) goes
//! through `write`, so one wrapper around the link records it all, and a new
//! way of sending cannot forget to. Raw bytes are kept as they were sent. A
//! credential becomes a `secret_redacted` frame with no data and no length
//! (RL-03, `WriteBytes::Secret`).
//!
//! A local terminal is not wrapped: nothing of it is recorded (RL-20).

use std::sync::Arc;

use serux_transport::{ByteLink, LinkError, LinkState, RxChunk};
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

use crate::device_session::DeviceSessions;

struct TxRecording {
    inner: Arc<dyn ByteLink>,
    sessions: Arc<DeviceSessions>,
    device: String,
    id: ConnectionId,
}

/// `link` with every successful write also recorded as TX in the session of
/// `device`. Receiving and state are the inner link's.
pub fn record_tx(
    link: Arc<dyn ByteLink>,
    sessions: Arc<DeviceSessions>,
    device: String,
    id: ConnectionId,
) -> Arc<dyn ByteLink> {
    Arc::new(TxRecording {
        inner: link,
        sessions,
        device,
        id,
    })
}

/// What the record gets for `bytes`. A credential is never copied: the marker
/// is an empty secret, which the record stores without data or length.
fn for_record(bytes: &WriteBytes) -> WriteBytes {
    match bytes {
        WriteBytes::Plain(plain) => WriteBytes::Plain(plain.clone()),
        WriteBytes::Secret(_) => WriteBytes::secret(Vec::new()),
    }
}

impl ByteLink for TxRecording {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        let recorded = for_record(&bytes);
        self.inner.write(bytes)?;
        // Only what went out is recorded. `record` never blocks and never fails
        // (RL-05): a full disk must not stop the person typing.
        self.sessions.record(
            &self.device,
            &self.id,
            Direction::Tx,
            OffsetDateTime::now_utc(),
            &recorded,
        );
        Ok(())
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.inner.subscribe()
    }

    fn state(&self) -> LinkState {
        self.inner.state()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
    use serux_store::testutil::TempDir;
    use serux_transport::mem_link::ConsoleMode;
    use serux_transport::serial::SendOptions;
    use serux_transport::{ByteLink, LinkError, MemLink};
    use serux_types::ids::{ConnectionId, DeviceId};
    use serux_types::secret::WriteBytes;
    use time::macros::datetime;

    use super::*;
    use crate::device_session::{DeviceSessions, NewConnection};
    use crate::terminal::Sessions;

    const CANARY: &str = "CANARY-tx-passw0rd-91b2";

    fn conn() -> ConnectionId {
        "com:com5".parse().expect("connection id")
    }

    fn device() -> DeviceSnapshot {
        DeviceSnapshot {
            id: DeviceId::new("thor-a").expect("device id"),
            name: "Thor A".into(),
            model_no: None,
            software_version: None,
            tags: vec![],
        }
    }

    struct Rig {
        _home: TempDir,
        sessions: Arc<DeviceSessions>,
        dir: PathBuf,
        raw: Arc<MemLink>,
        link: Arc<dyn ByteLink>,
    }

    /// A recorded serial connection over a `MemLink`, with the TX wrapper on it.
    fn rig() -> Rig {
        let home = TempDir::new();
        let sessions = Arc::new(DeviceSessions::new(home.path().to_path_buf()));
        let dir = sessions
            .open(
                &device(),
                NewConnection {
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
                datetime!(2026-11-24 10:00:00 UTC),
            )
            .expect("open the device session");
        let raw = MemLink::new(ConsoleMode::Silent);
        let inner: Arc<dyn ByteLink> = raw.clone();
        let link = record_tx(inner, Arc::clone(&sessions), "thor-a".into(), conn());
        Rig {
            _home: home,
            sessions,
            dir,
            raw,
            link,
        }
    }

    impl Rig {
        /// The connection log as text, after the queue is written out.
        fn log(&self) -> String {
            self.sessions
                .flush("thor-a", datetime!(2026-11-24 10:01:00 UTC))
                .expect("flush");
            std::fs::read_to_string(self.dir.join("conn-com-com5.jsonl")).unwrap_or_default()
        }
    }

    fn plain(text: &str) -> WriteBytes {
        WriteBytes::Plain(text.as_bytes().to_vec())
    }

    #[test]
    fn tx_what_is_typed_is_recorded_as_sent_and_reaches_the_device() {
        let r = rig();
        r.link.write(plain("root\n")).expect("write");
        assert_eq!(r.raw.written(), b"root\n");
        let log = r.log();
        assert!(log.contains("\"tx\""), "{log}");
        assert!(log.contains("root"), "{log}");
    }

    #[test]
    fn tx_the_terminal_input_path_is_recorded() {
        let r = rig();
        let terminals = Sessions::default();
        terminals
            .attach("com:com5", Arc::clone(&r.link), Box::new(|| {}))
            .expect("attach");
        terminals
            .write_input("com:com5", b"ls -l\n".to_vec())
            .expect("type");
        let log = r.log();
        assert!(log.contains("\"tx\"") && log.contains("ls -l"), "{log}");
    }

    #[test]
    fn tx_a_paste_is_recorded() {
        let r = rig();
        crate::serial_commands::paste_to(
            &*r.link,
            &SendOptions::default(),
            "ping 1\n",
            &mut |_| {},
        )
        .expect("paste");
        let log = r.log();
        assert!(log.contains("\"tx\"") && log.contains("ping 1"), "{log}");
    }

    #[test]
    fn tx_a_credential_is_a_marker_with_no_content_and_no_length() {
        let r = rig();
        r.link
            .write(WriteBytes::secret(CANARY.as_bytes().to_vec()))
            .expect("write");
        assert_eq!(r.raw.written(), CANARY.as_bytes(), "it still goes out");
        let log = r.log();
        assert!(log.contains("secret_redacted"), "{log}");
        assert!(!log.contains(CANARY), "{log}");
        let hex: String = CANARY.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(!log.contains(&hex), "{log}");
        // No length either: the marker frame has no field beyond these four. A
        // search of the whole log for "23" would also hit the timestamps.
        let marker = log
            .lines()
            .find(|l| l.contains("secret_redacted"))
            .expect("a marker frame");
        let frame: serde_json::Value = serde_json::from_str(marker).expect("a JSON frame");
        let mut keys: Vec<_> = frame
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(keys, ["dir", "kind", "ts", "v"], "{marker}");
        assert_eq!(frame["dir"], "tx");
    }

    #[test]
    fn tx_bytes_that_were_not_sent_are_not_recorded() {
        let r = rig();
        r.raw.disconnect();
        assert_eq!(r.link.write(plain("never sent\n")), Err(LinkError::Closed));
        let log = r.log();
        assert!(!log.contains("never sent"), "{log}");
        assert!(!log.contains("\"tx\""), "{log}");
    }

    #[test]
    fn tx_receiving_and_state_are_the_inner_links() {
        let r = rig();
        let mut rx = r.link.subscribe();
        r.raw.push_rx(b"hello");
        assert_eq!(&*rx.try_recv().expect("chunk").bytes, b"hello");
        assert_eq!(r.link.state(), serux_transport::LinkState::Open);
        r.raw.disconnect();
        assert_eq!(r.link.state(), serux_transport::LinkState::Closed);
    }
}
