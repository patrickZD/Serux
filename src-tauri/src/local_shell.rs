//! Local terminals: the wiring between `serux-pty` and the window (T99,
//! DESIGN.md 4.17.2, ADR-0049).
//!
//! A local terminal is opened through `Sessions::attach` and `stream_to_ui`
//! only. It never goes through `DeviceSessions`, `recording_pump` or
//! `start_term_model`: those write to disk and feed what the AI can read, and
//! a local terminal must do neither (RL-20, DESIGN.md 4.17.3).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serux_pty::{launch_items, LaunchItem, PtyExit, PtyLink, PtySpec, SystemEnv};
use serux_transport::{Batcher, ByteLink, LinkState};
use serux_types::ids::LocalShellId;
use serux_types::status::ConnectionStatus;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{command, AppHandle, Emitter, State};

use crate::serial_commands::{OpenFailure, CONNECTION_STATE_EVENT};
use crate::session_list::SessionView;
use crate::terminal::{stream_to_ui, Sessions};

/// How often the exit watcher looks at its shell.
const EXIT_POLL: Duration = Duration::from_millis(50);

/// Longest prefix of the item id used in a terminal id, so `<prefix>-<n>` fits
/// the 32 character slug limit.
const SLUG_PREFIX_MAX: usize = 24;

/// One open local terminal.
pub struct Shell {
    id: String,
    label: String,
    /// The launch item it was started from, for starting it again.
    item_id: String,
    /// File name of the program, shown under the tab name in the close prompt.
    program: String,
    pty: Arc<PtyLink>,
    /// Set when the user closed it, so the exit watcher stays quiet.
    removed: AtomicBool,
}

impl Shell {
    /// False once the shell has ended, by itself or because it was closed.
    pub fn is_running(&self) -> bool {
        self.pty.state() == LinkState::Open
    }
}

/// What `open` hands back: the id and tab name for the window, and the link and
/// stop flag the caller streams from.
pub struct Opened {
    pub id: String,
    pub label: String,
    /// File name of the program, for the close prompt.
    pub target: String,
    pub token: u64,
    pub link: Arc<PtyLink>,
    pub stop: Arc<AtomicBool>,
}

/// The `connection-state` event of a local terminal that ended by itself. The
/// exit code is absent when the system gave none: never read as 0 (RL-09).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalStateEvent {
    pub connection_id: String,
    pub status: &'static str,
    pub reason: Option<String>,
    pub exit_code: Option<u32>,
}

/// Registry of open local terminals, kept in Tauri `State`.
#[derive(Default)]
pub struct LocalShells {
    inner: Mutex<HashMap<String, Arc<Shell>>>,
    next: AtomicU64,
}

impl LocalShells {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Arc<Shell>>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, id: &str) -> Option<Arc<Shell>> {
        self.lock().get(id).cloned()
    }

    /// Start the launch item `item_id` and register it with `terminals`.
    pub fn open(
        &self,
        terminals: &Sessions,
        items: &[LaunchItem],
        item_id: &str,
        size: (u16, u16),
        cwd: Option<PathBuf>,
    ) -> Result<Opened, OpenFailure> {
        let item = items
            .iter()
            .find(|i| i.id == item_id)
            .ok_or_else(|| OpenFailure::of("unknownItem", "no such launch item"))?;
        let spec = PtySpec {
            program: item.program.clone(),
            args: item.args.clone(),
            cwd,
            cols: size.0,
            rows: size.1,
        };
        let pty =
            PtyLink::spawn(&spec).map_err(|e| OpenFailure::of("spawnFailed", e.to_string()))?;
        match self.register(terminals, item, &pty) {
            Ok(opened) => Ok(opened),
            Err(failure) => {
                pty.close();
                Err(failure)
            }
        }
    }

    fn register(
        &self,
        terminals: &Sessions,
        item: &LaunchItem,
        pty: &Arc<PtyLink>,
    ) -> Result<Opened, OpenFailure> {
        let n = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let id = LocalShellId::new(&format!("{}-{n}", slug_prefix(&item.id)))
            .map_err(|e| OpenFailure::of("error", e.to_string()))?
            .to_string();
        // The session ends the terminal in a thread: closing waits for the shell
        // and `Sessions` holds its lock while it runs the closer.
        let closing = Arc::clone(pty);
        let closer = Box::new(move || {
            std::thread::spawn(move || closing.close());
        });
        let link: Arc<dyn ByteLink> = pty.clone();
        let stop = terminals
            .attach(&id, link, closer)
            .map_err(|_| OpenFailure::of("error", "the terminal could not be attached"))?;
        let shell = Arc::new(Shell {
            id: id.clone(),
            label: item.label.clone(),
            item_id: item.id.clone(),
            program: file_name(&item.program),
            pty: Arc::clone(pty),
            removed: AtomicBool::new(false),
        });
        self.lock().insert(id.clone(), shell);
        Ok(Opened {
            token: terminals.token_of(&id).unwrap_or(0),
            label: item.label.clone(),
            target: file_name(&item.program),
            link: Arc::clone(pty),
            stop,
            id,
        })
    }

    /// Tell the shell the window changed size. `Ok(false)` when `id` is not a
    /// local terminal, so the caller can try other kinds. A shell that has
    /// already ended ignores it.
    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<bool, OpenFailure> {
        let Some(shell) = self.get(id) else {
            return Ok(false);
        };
        if shell.is_running() {
            shell
                .pty
                .resize(cols, rows)
                .map_err(|e| OpenFailure::of("error", e.to_string()))?;
        }
        Ok(true)
    }

    /// Take `id` out of the registry and end its shell. False if it was not one.
    pub fn close(&self, terminals: &Sessions, id: &str) -> bool {
        let Some(shell) = self.lock().remove(id) else {
            return false;
        };
        shell.removed.store(true, Ordering::SeqCst);
        // One call ends both halves: the stream to the window and the shell.
        if let Some(token) = terminals.token_of(id) {
            terminals.remove_if_current(id, token);
        }
        std::thread::spawn(move || shell.pty.close());
        true
    }

    /// End every local terminal and wait for it. Used when the app exits.
    pub fn close_all(&self) {
        let all: Vec<Arc<Shell>> = self.lock().drain().map(|(_, s)| s).collect();
        for shell in all {
            shell.removed.store(true, Ordering::SeqCst);
            shell.pty.close();
        }
    }

    /// The open terminals as the window draws them.
    pub fn views(&self) -> Vec<SessionView> {
        self.lock()
            .values()
            .map(|s| {
                let running = s.is_running();
                let status = if running {
                    ConnectionStatus::Connected
                } else {
                    ConnectionStatus::Disconnected
                };
                let reason = (!running).then(|| "the shell exited".to_owned());
                let exit_code = match s.pty.exit() {
                    Some(PtyExit::Code(code)) => Some(code),
                    _ => None,
                };
                SessionView::local(
                    &s.id, &s.label, &s.program, status, reason, &s.item_id, exit_code,
                )
            })
            .collect()
    }
}

/// Watch `shell` and call `emit` once when it ends by itself. A shell the user
/// closed is not reported: the tab is already gone. One small thread per
/// terminal, because the exit comes from the pty thread, not from the window.
pub fn watch_exit(shell: Arc<Shell>, emit: impl Fn(LocalStateEvent) + Send + 'static) {
    std::thread::spawn(move || loop {
        if shell.removed.load(Ordering::SeqCst) {
            return;
        }
        if let Some(exit) = shell.pty.exit() {
            let exit_code = match exit {
                PtyExit::Code(code) => Some(code),
                PtyExit::Unknown => None,
            };
            emit(LocalStateEvent {
                connection_id: shell.id.clone(),
                status: ConnectionStatus::Disconnected.as_str(),
                reason: Some("the shell exited".to_owned()),
                exit_code,
            });
            return;
        }
        std::thread::sleep(EXIT_POLL);
    });
}

/// `<item id>` as a slug prefix: lower case letters and digits, other
/// characters become `-`, at most `SLUG_PREFIX_MAX` characters.
fn slug_prefix(item_id: &str) -> String {
    item_id
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(SLUG_PREFIX_MAX)
        .collect()
}

fn file_name(program: &str) -> String {
    program
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(program)
        .to_owned()
}

fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from)
}

/// A shell every test machine has, for tests in other modules: `cmd.exe` on
/// Windows, `/bin/sh` elsewhere.
#[cfg(test)]
pub(crate) fn test_item() -> LaunchItem {
    LaunchItem {
        id: "test".into(),
        label: "Local test".into(),
        program: if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into(),
        args: vec![],
    }
}

/// One entry of the launch item list as the window draws it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    pub id: String,
    pub label: String,
}

/// What the window gets when a local terminal opened.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedShell {
    pub connection_id: String,
    pub label: String,
    pub target: String,
    pub token: u64,
}

impl From<&Opened> for OpenedShell {
    fn from(opened: &Opened) -> Self {
        Self {
            connection_id: opened.id.clone(),
            label: opened.label.clone(),
            target: opened.target.clone(),
            token: opened.token,
        }
    }
}

/// The shells this machine can start. Looking starts no process.
#[command]
pub async fn local_shell_items() -> Result<Vec<ItemView>, ()> {
    Ok(launch_items(&SystemEnv)
        .into_iter()
        .map(|i| ItemView {
            id: i.id,
            label: i.label,
        })
        .collect())
}

/// Open a local terminal and stream it into `on_data`.
#[command]
pub async fn local_shell_open(
    item: String,
    cols: u16,
    rows: u16,
    on_data: Channel<InvokeResponseBody>,
    app: AppHandle,
    terminals: State<'_, Sessions>,
    shells: State<'_, LocalShells>,
) -> Result<OpenedShell, OpenFailure> {
    let items = launch_items(&SystemEnv);
    let opened = shells.open(&terminals, &items, &item, (cols, rows), home_dir())?;
    let reply = OpenedShell::from(&opened);
    let batcher = Batcher::new(opened.link.subscribe());
    stream_to_ui(batcher, terminals.get(&opened.id), opened.stop, on_data);
    if let Some(shell) = shells.get(&reply.connection_id) {
        watch_exit(shell, move |event| {
            // Best effort: a window that is gone has nothing to update.
            let _ = app.emit(CONNECTION_STATE_EVENT, event);
        });
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serux_pty::LaunchItem;
    use serux_transport::{Batcher, ByteLink};

    use super::*;
    use crate::screen_stream::{Sink, WindowGone};
    use crate::terminal::{reattach_session, stream_to_sink, Sessions};

    #[cfg(windows)]
    const ENTER: &str = "\r";
    #[cfg(not(windows))]
    const ENTER: &str = "\n";

    const PATIENCE: Duration = Duration::from_secs(10);

    #[cfg(windows)]
    fn item() -> LaunchItem {
        LaunchItem {
            id: "test".into(),
            label: "Local test".into(),
            program: "cmd.exe".into(),
            args: vec![],
        }
    }
    #[cfg(not(windows))]
    fn item() -> LaunchItem {
        LaunchItem {
            id: "test".into(),
            label: "Local test".into(),
            program: "/bin/sh".into(),
            args: vec![],
        }
    }

    /// A window that keeps what it is sent.
    #[derive(Default)]
    struct Collect(Mutex<Vec<u8>>);

    impl Collect {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
        }
    }

    impl Sink for Collect {
        fn send(&self, _ts: time::OffsetDateTime, bytes: &[u8]) -> Result<(), WindowGone> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(())
        }
    }

    struct Fixture {
        shells: LocalShells,
        terminals: Sessions,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                shells: LocalShells::default(),
                terminals: Sessions::default(),
            }
        }

        /// Open the test shell and stream it into `window`, as the command does.
        fn open(&self, window: &Arc<Collect>) -> Opened {
            let opened = self
                .shells
                .open(&self.terminals, &[item()], "test", (80, 24), None)
                .expect("open the local shell");
            let batcher = Batcher::new(opened.link.subscribe());
            let sink: Arc<dyn Sink> = window.clone();
            stream_to_sink(
                batcher,
                self.terminals.get(&opened.id),
                opened.stop.clone(),
                sink,
            );
            opened
        }

        fn type_text(&self, id: &str, text: &str) {
            self.terminals
                .write_input(id, text.as_bytes().to_vec())
                .expect("write to the local shell");
        }
    }

    /// Wait until `window` shows `needle`, answering ConPTY's cursor query the
    /// way xterm.js does in the app.
    fn wait_shown(fx: &Fixture, id: &str, window: &Collect, needle: &str) {
        let deadline = Instant::now() + PATIENCE;
        let mut answered = 0;
        while Instant::now() < deadline {
            let text = window.text();
            if text.contains(needle) {
                return;
            }
            let asked = text.matches("\x1b[6n").count();
            while answered < asked {
                fx.type_text(id, "\x1b[1;1R");
                answered += 1;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("`{needle}` not shown in time, got: {:?}", window.text());
    }

    #[test]
    fn local_shell_typed_text_is_echoed_to_the_window() {
        let fx = Fixture::new();
        let window = Arc::new(Collect::default());
        let opened = fx.open(&window);
        fx.type_text(&opened.id, &format!("echo serux-local-ok{ENTER}"));
        wait_shown(&fx, &opened.id, &window, "serux-local-ok");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_id_is_a_pty_id_that_a_connection_id_refuses() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        assert!(opened.id.parse::<serux_types::ids::LocalShellId>().is_ok());
        assert!(opened.id.parse::<serux_types::ids::ConnectionId>().is_err());
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_resize_reaches_the_pty() {
        let fx = Fixture::new();
        let window = Arc::new(Collect::default());
        let opened = fx.open(&window);
        assert_eq!(fx.shells.resize(&opened.id, 100, 30), Ok(true));
        assert_eq!(fx.shells.resize("com:not-local", 100, 30), Ok(false));
        #[cfg(unix)]
        {
            fx.type_text(&opened.id, &format!("stty size{ENTER}"));
            wait_shown(&fx, &opened.id, &window, "30 100");
        }
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_closed_is_gone_from_the_list_and_the_shell_ends() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        assert_eq!(fx.shells.views().len(), 1);
        let shell = fx.shells.get(&opened.id).expect("registered");
        assert!(fx.shells.close(&fx.terminals, &opened.id));
        assert!(fx.shells.views().is_empty());
        assert!(
            !fx.shells.close(&fx.terminals, &opened.id),
            "a second close finds nothing"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while shell.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!shell.is_running(), "the shell is still running");
    }

    #[test]
    fn local_shell_reattach_replays_what_the_old_window_saw() {
        let fx = Fixture::new();
        let first = Arc::new(Collect::default());
        let opened = fx.open(&first);
        fx.type_text(&opened.id, &format!("echo serux-before-reload{ENTER}"));
        wait_shown(&fx, &opened.id, &first, "serux-before-reload");

        let second = Arc::new(Collect::default());
        let session = fx.terminals.get(&opened.id).expect("session");
        let sink: Arc<dyn Sink> = second.clone();
        reattach_session(&session, sink).expect("reattach");
        assert!(second.text().contains("serux-before-reload"));
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_exit_sends_a_state_event_with_the_code() {
        let fx = Fixture::new();
        let window = Arc::new(Collect::default());
        let opened = fx.open(&window);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let shell = fx.shells.get(&opened.id).expect("registered");
        watch_exit(shell, move |e| sink.lock().unwrap().push(e));
        fx.type_text(&opened.id, &format!("exit 3{ENTER}"));

        let deadline = Instant::now() + PATIENCE;
        let mut answered = false;
        while events.lock().unwrap().is_empty() && Instant::now() < deadline {
            // Answer ConPTY's cursor query once, as xterm.js does in the app.
            if !answered && window.text().contains("\x1b[6n") {
                answered = true;
                fx.type_text(&opened.id, "\x1b[1;1R");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let got = events.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "one event: {got:?}");
        assert_eq!(got[0].connection_id, opened.id);
        assert_eq!(got[0].status, "disconnected");
        assert_eq!(got[0].exit_code, Some(3));
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_closed_by_the_user_sends_no_state_event() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let shell = fx.shells.get(&opened.id).expect("registered");
        watch_exit(shell, move |e| sink.lock().unwrap().push(e));
        fx.shells.close(&fx.terminals, &opened.id);
        std::thread::sleep(Duration::from_millis(500));
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn local_shell_an_unknown_item_is_a_fixed_error() {
        let fx = Fixture::new();
        let err = fx
            .shells
            .open(&fx.terminals, &[item()], "no-such-item", (80, 24), None)
            .err()
            .expect("must fail");
        assert_eq!(err.kind, "unknownItem");
        assert!(fx.shells.views().is_empty());
    }

    #[test]
    fn local_shell_a_program_that_vanished_reports_why_and_leaves_nothing_open() {
        let fx = Fixture::new();
        let mut gone = item();
        gone.program = "serux-vanished-program-4f81".into();
        let err = fx
            .shells
            .open(&fx.terminals, &[gone], "test", (80, 24), None)
            .err()
            .expect("must fail");
        assert_eq!(err.kind, "spawnFailed");
        assert!(fx.shells.views().is_empty());
    }

    #[test]
    fn local_shell_the_list_entry_has_no_device_and_names_the_program() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        let views = fx.shells.views();
        let json = serde_json::to_value(&views[0]).unwrap();
        assert_eq!(json["connectionId"], opened.id);
        assert_eq!(json["kind"], "local");
        assert_eq!(json["name"], "Local test");
        assert_eq!(json["status"], "connected");
        assert!(json.get("deviceId").is_none(), "no device: {json}");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_the_list_entry_names_the_launch_item_so_the_window_can_start_it_again() {
        let fx = Fixture::new();
        fx.open(&Arc::new(Collect::default()));
        let json = serde_json::to_value(&fx.shells.views()[0]).unwrap();
        assert_eq!(json["launchItem"], "test");
        assert!(json.get("exitCode").is_none(), "it still runs: {json}");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_an_ended_shell_is_listed_disconnected_with_its_exit_code() {
        let fx = Fixture::new();
        let window = Arc::new(Collect::default());
        let opened = fx.open(&window);
        fx.type_text(&opened.id, &format!("exit 3{ENTER}"));

        let deadline = Instant::now() + PATIENCE;
        let mut answered = false;
        let json = loop {
            if !answered && window.text().contains("\x1b[6n") {
                answered = true;
                fx.type_text(&opened.id, "\x1b[1;1R");
            }
            let json = serde_json::to_value(&fx.shells.views()[0]).unwrap();
            if json["status"] == "disconnected" || Instant::now() > deadline {
                break json;
            }
            std::thread::sleep(Duration::from_millis(20));
        };

        assert_eq!(json["status"], "disconnected", "{json}");
        assert_eq!(json["exitCode"], 3, "{json}");
        assert_eq!(json["reason"], "the shell exited", "{json}");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_a_shell_closed_from_outside_has_no_exit_code_in_the_list() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        let shell = fx.shells.get(&opened.id).expect("registered");
        shell.pty.close();
        let json = serde_json::to_value(&fx.shells.views()[0]).unwrap();
        assert_eq!(json["status"], "disconnected");
        assert!(json.get("exitCode").is_none(), "no code was given: {json}");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_the_open_reply_names_the_program_for_the_tab() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        let expected = if cfg!(windows) { "cmd.exe" } else { "sh" };
        assert_eq!(opened.target, expected);
        assert_eq!(opened.label, "Local test");
        let json = serde_json::to_value(OpenedShell::from(&opened)).expect("json");
        assert_eq!(json["connectionId"], opened.id);
        assert_eq!(json["target"], expected);
        assert_eq!(json["label"], "Local test");
        fx.shells.close_all();
    }

    #[test]
    fn local_shell_every_open_gets_its_own_id() {
        let fx = Fixture::new();
        let a = fx.open(&Arc::new(Collect::default()));
        let b = fx.open(&Arc::new(Collect::default()));
        assert_ne!(a.id, b.id);
        assert_eq!(fx.shells.views().len(), 2);
        fx.shells.close_all();
        assert!(fx.shells.views().is_empty());
    }

    #[test]
    fn local_shell_stop_flag_of_a_closed_terminal_is_set() {
        let fx = Fixture::new();
        let opened = fx.open(&Arc::new(Collect::default()));
        let stop: Arc<AtomicBool> = opened.stop.clone();
        fx.shells.close(&fx.terminals, &opened.id);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !stop.load(std::sync::atomic::Ordering::Relaxed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    }
}
