//! A local terminal leaves nothing on disk and is on no list (T100, AC-37,
//! AC-148, RL-20, ADR-0049). A device connection is recorded in the same home
//! at the same time, so every check below could fail: the scan finds the
//! device's bytes and the lists show the device's session.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
use serux_store::testutil::TempDir;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, MemLink};
use serux_types::ids::{ConnectionId, DeviceId};
use serux_types::secret::WriteBytes;
use time::macros::datetime;

use crate::device_session::{DeviceSessions, NewConnection};
use crate::export_commands::{list_in, range_in, tail_in};
use crate::local_shell::{test_item, LocalShells};
use crate::recent_commands::recent_in;
use crate::recording_pump::{self, Target};
use crate::terminal::Sessions;

const LOCAL_CANARY: &str = "LOCAL-CANARY-7f3a91";
const DEVICE_MARKER: &str = "device-marker-5c2e08";

#[cfg(windows)]
const ENTER: &str = "\r";
#[cfg(not(windows))]
const ENTER: &str = "\n";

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

fn new_connection() -> NewConnection {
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
    }
}

/// Every file under `dir`, with its bytes.
fn files_under(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in std::fs::read_dir(&next).expect("read dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                found.push((path, bytes));
            }
        }
    }
    found
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

/// Read the shell's output until `needle` shows, answering ConPTY's cursor
/// query the way xterm.js does in the app. Returns everything read so far.
pub(crate) fn wait_for_output(link: &dyn ByteLink, needle: &str) -> String {
    let mut rx = link.subscribe();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = String::new();
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(chunk) => {
                let text = String::from_utf8_lossy(&chunk.bytes).into_owned();
                if text.contains("\x1b[6n") {
                    let _ = link.write(WriteBytes::Plain(b"\x1b[1;1R".to_vec()));
                }
                seen.push_str(&text);
                if seen.contains(needle) {
                    return seen;
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    panic!("`{needle}` never reached the output: {seen:?}");
}

struct World {
    home: TempDir,
    device_sessions: Arc<DeviceSessions>,
    terminals: Sessions,
    shells: LocalShells,
    session_dir: PathBuf,
}

/// A device connection that is recorded, and a local terminal that ran
/// `echo <canary>` and was then closed.
async fn world() -> World {
    let home = TempDir::new();
    let device_sessions = Arc::new(DeviceSessions::new(home.path().to_path_buf()));
    let session_dir = device_sessions
        .open(
            &device(),
            new_connection(),
            datetime!(2026-11-24 10:00:00 UTC),
        )
        .expect("open the device session");
    let link = MemLink::new(ConsoleMode::Silent);
    let stop = Arc::new(AtomicBool::new(false));
    let pump = tokio::spawn(recording_pump::run(
        link.clone(),
        Target {
            sessions: Arc::clone(&device_sessions),
            device: "thor-a".into(),
            id: conn(),
        },
        stop.clone(),
    ));
    tokio::time::sleep(Duration::from_millis(60)).await;
    link.push_rx(DEVICE_MARKER.as_bytes());

    let terminals = Sessions::default();
    let shells = LocalShells::default();
    let opened = shells
        .open(&terminals, &[test_item()], "test", (80, 24), None)
        .expect("open the local shell");
    terminals
        .write_input(
            &opened.id,
            format!("echo {LOCAL_CANARY}{ENTER}").into_bytes(),
        )
        .expect("type into the local shell");
    wait_for_output(opened.link.as_ref(), LOCAL_CANARY);
    assert!(shells.close(&terminals, &opened.id));

    tokio::time::sleep(Duration::from_millis(300)).await;
    stop.store(true, Ordering::Relaxed);
    pump.await.expect("pump");
    device_sessions
        .close("thor-a", &conn(), datetime!(2026-11-24 10:05:00 UTC))
        .expect("close the device session");
    World {
        home,
        device_sessions,
        terminals,
        shells,
        session_dir,
    }
}

#[tokio::test]
async fn local_shell_isolation_nothing_the_shell_printed_reaches_serux_home() {
    let w = world().await;
    let files = files_under(w.home.path());
    assert!(
        files.iter().any(|(_, b)| contains(b, DEVICE_MARKER)),
        "control: the device's own bytes are on disk, so the scan can find bytes"
    );
    for (path, bytes) in &files {
        assert!(
            !contains(bytes, LOCAL_CANARY),
            "the local terminal's output is in {}",
            path.display()
        );
        assert!(
            !contains(bytes, "pty:"),
            "a local terminal id is in {}",
            path.display()
        );
    }
}

#[tokio::test]
async fn local_shell_isolation_the_lists_hold_only_the_device_session() {
    let w = world().await;
    let exportable = list_in(w.home.path(), &[]).expect("export list");
    assert_eq!(exportable.len(), 1);
    let ids: Vec<_> = exportable[0].connections.iter().map(|c| &c.id).collect();
    assert_eq!(ids, ["com:com5"]);

    let recent = recent_in(w.home.path()).expect("recent list");
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].device_id, "thor-a");
}

#[tokio::test]
async fn local_shell_isolation_the_record_has_no_such_connection() {
    let w = world().await;
    let session = w
        .session_dir
        .file_name()
        .and_then(|n| n.to_str())
        .expect("session name")
        .to_owned();
    // Control: the device's connection reads back.
    assert!(tail_in(w.home.path(), &session, "com:com5", 10).is_ok());
    // A local id was never recorded, so both reads fail.
    assert!(tail_in(w.home.path(), &session, "pty:local-test-1", 10).is_err());
    assert!(range_in(w.home.path(), &session, "pty:local-test-1", 0, i64::MAX).is_err());
}

#[tokio::test]
async fn local_shell_isolation_the_local_terminal_is_not_a_device_session() {
    let w = world().await;
    assert!(w.shells.views().is_empty(), "it was closed");
    assert!(w.terminals.get("pty:local-test-1").is_none());
    // The device session has one connection: the device's.
    let meta = serux_store::meta::read_meta(&w.session_dir).expect("meta");
    assert_eq!(meta.connections.len(), 1);
    assert_eq!(meta.connections[0].id.to_string(), "com:com5");
    drop(w.device_sessions);
}
