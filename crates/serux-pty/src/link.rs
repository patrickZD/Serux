//! `PtyLink`: one shell on a pseudo terminal, as a `ByteLink` (DESIGN.md
//! 4.17.2, ADR-0049).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, Child, ChildKiller, CommandBuilder, MasterPty, PtySize};
use serux_transport::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

use crate::error::PtyError;

/// What to start and how big the window is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PtySpec {
    pub program: String,
    pub args: Vec<String>,
    /// Starting directory. `None` leaves it to the system.
    pub cwd: Option<PathBuf>,
    pub cols: u16,
    pub rows: u16,
}

impl PtySpec {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            cols: 80,
            rows: 24,
        }
    }
}

/// Largest piece read in one call.
const READ_BUFFER: usize = 16 * 1024;

/// How long `close` waits for the shell to leave after the terminal is closed,
/// before it ends the shell by force (spec 6, AC-146).
const CLOSE_GRACE: Duration = Duration::from_secs(2);

/// Most bytes kept for a first subscriber that has not come yet. A shell prints
/// a prompt, not megabytes, before the window attaches; the cap only stops a
/// runaway program from growing it without end.
const EARLY_LIMIT: usize = 1024 * 1024;

/// What the shell printed before anyone subscribed. The window attaches after
/// `spawn` returns, and ConPTY's first cursor query (`ESC [ 6 n`) would be lost
/// otherwise: the shell then waits for an answer that never comes.
#[derive(Default)]
struct Early {
    held: Vec<RxChunk>,
    held_bytes: usize,
    /// True once a subscriber took what was held; chunks then go straight out.
    handed_over: bool,
}

/// How long `close` waits after a forced kill. The kill is immediate; this only
/// covers the operating system reporting it.
const KILL_GRACE: Duration = Duration::from_millis(500);

/// Lock a mutex, recovering the data if another thread panicked while holding
/// it. The guarded values are plain handles, so they stay usable.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How a shell ended. A missing status is `Unknown`, never 0 (RL-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PtyExit {
    Code(u32),
    Unknown,
}

pub struct PtyLink {
    tx: broadcast::Sender<RxChunk>,
    early: Arc<Mutex<Early>>,
    open: Arc<AtomicBool>,
    /// Set by `close` before anything is torn down, so the waiter knows the
    /// end was ours and the status it sees is not the shell's own.
    closing: Arc<AtomicBool>,
    exit: Arc<Mutex<Option<PtyExit>>>,
    pid: Option<u32>,
    /// Dropped by `close`, which closes the pseudo terminal.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

impl PtyLink {
    /// Start `spec.program` on a new pseudo terminal. The environment is the
    /// Serux process's own: nothing is added, removed or rewritten (spec 5).
    pub fn spawn(spec: &PtySpec) -> Result<Arc<Self>, PtyError> {
        let pair = native_pty_system()
            .openpty(size(spec.cols, spec.rows))
            .map_err(|e| PtyError::Open(e.to_string()))?;
        let child = pair
            .slave
            .spawn_command(command(spec))
            .map_err(|e| PtyError::Spawn {
                program: spec.program.clone(),
                reason: e.to_string(),
            })?;
        // The slave end stays open in this process only until the child holds
        // its own copy; dropping it lets the reader see EOF when the child ends.
        drop(pair.slave);
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| PtyError::Io(e.to_string()))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| PtyError::Io(e.to_string()))?;

        let (tx, _) = broadcast::channel(RX_CHANNEL_CAPACITY);
        let open = Arc::new(AtomicBool::new(true));
        let closing = Arc::new(AtomicBool::new(false));
        let exit = Arc::new(Mutex::new(None));
        let (pid, killer) = (child.process_id(), child.clone_killer());
        let early = Arc::new(Mutex::new(Early::default()));
        start_reader(reader, tx.clone(), early.clone(), open.clone())?;
        start_waiter(child, open.clone(), closing.clone(), exit.clone())?;
        Ok(Arc::new(Self {
            tx,
            early,
            open,
            closing,
            exit,
            pid,
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            killer: Mutex::new(killer),
        }))
    }

    /// Tell the shell the window changed size.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), PtyError> {
        match lock(&self.master).as_ref() {
            Some(master) => master
                .resize(size(cols, rows))
                .map_err(|e| PtyError::Resize(e.to_string())),
            None => Err(PtyError::Resize("the terminal is closed".into())),
        }
    }

    /// How the shell ended: `None` while it runs. A shell that ends by itself
    /// gives its exit code. One that `close` ended, or whose status the system
    /// does not give, is `Unknown`: no code is never read as 0 (RL-09).
    pub fn exit(&self) -> Option<PtyExit> {
        *lock(&self.exit)
    }

    /// Process id of the shell, for tests and diagnostics.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    fn wait_for_exit(&self, grace: Duration) -> bool {
        let deadline = Instant::now() + grace;
        while self.exit().is_none() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// End the shell and what runs in it, and release the pseudo terminal.
    /// Safe to call twice.
    ///
    /// Closing the terminal comes first: Windows tells the attached console
    /// processes the console is gone, Linux hangs up the session. A shell that
    /// has not left after `CLOSE_GRACE` is killed. No `unsafe` and no process
    /// group are involved (plan PD4).
    pub fn close(&self) {
        self.closing.store(true, Ordering::SeqCst);
        self.open.store(false, Ordering::SeqCst);
        lock(&self.writer).take();
        lock(&self.master).take();
        if !self.wait_for_exit(CLOSE_GRACE) {
            let _ = lock(&self.killer).kill();
            self.wait_for_exit(KILL_GRACE);
        }
    }
}

/// A thread per terminal waits for the shell to end and records how. The read
/// thread cannot do it: on Windows the reader sees no end of file until the
/// terminal is closed, even after the shell is gone.
fn start_waiter(
    mut child: Box<dyn Child + Send + Sync>,
    open: Arc<AtomicBool>,
    closing: Arc<AtomicBool>,
    exit: Arc<Mutex<Option<PtyExit>>>,
) -> Result<(), PtyError> {
    std::thread::Builder::new()
        .name("pty-wait".into())
        .spawn(move || {
            let status = child.wait();
            let ended = match status {
                Ok(s) if s.signal().is_none() && !closing.load(Ordering::SeqCst) => {
                    PtyExit::Code(s.exit_code())
                }
                _ => PtyExit::Unknown,
            };
            *lock(&exit) = Some(ended);
            open.store(false, Ordering::SeqCst);
        })
        .map(|_| ())
        .map_err(|e| PtyError::Io(e.to_string()))
}

impl Drop for PtyLink {
    fn drop(&mut self) {
        self.close();
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn command(spec: &PtySpec) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(&spec.program);
    cmd.args(&spec.args);
    if let Some(dir) = &spec.cwd {
        cmd.cwd(dir);
    }
    cmd
}

/// One thread per terminal reads the shell's output, so a busy terminal never
/// slows another one (RL-05, AC-153). Chunks go to a `broadcast` channel,
/// which drops the oldest chunk for a subscriber that has fallen behind.
fn start_reader(
    mut reader: Box<dyn Read + Send>,
    tx: broadcast::Sender<RxChunk>,
    early: Arc<Mutex<Early>>,
    open: Arc<AtomicBool>,
) -> Result<(), PtyError> {
    std::thread::Builder::new()
        .name("pty-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; READ_BUFFER];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let chunk = RxChunk {
                            ts: OffsetDateTime::now_utc(),
                            bytes: Arc::from(&buf[..n]),
                        };
                        let mut early = lock(&early);
                        if early.handed_over {
                            // `send` fails only when nobody is subscribed.
                            let _ = tx.send(chunk);
                        } else if early.held_bytes + n <= EARLY_LIMIT {
                            early.held_bytes += n;
                            early.held.push(chunk);
                        }
                    }
                }
            }
            open.store(false, Ordering::SeqCst);
        })
        .map(|_| ())
        .map_err(|e| PtyError::Io(e.to_string()))
}

impl ByteLink for PtyLink {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        if !self.open.load(Ordering::SeqCst) {
            return Err(LinkError::Closed);
        }
        // A credential goes out like any bytes and is never copied or kept
        // (RL-03).
        let mut guard = lock(&self.writer);
        let writer = guard.as_mut().ok_or(LinkError::Closed)?;
        writer
            .write_all(bytes.as_slice())
            .and_then(|()| writer.flush())
            .map_err(|e| LinkError::Io(e.to_string()))
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        // The reader needs this lock to send, so the held chunks reach the new
        // receiver before any later one.
        let mut early = lock(&self.early);
        let rx = self.tx.subscribe();
        if !early.handed_over {
            early.handed_over = true;
            early.held_bytes = 0;
            for chunk in std::mem::take(&mut early.held) {
                let _ = self.tx.send(chunk);
            }
        }
        rx
    }

    fn state(&self) -> LinkState {
        if self.open.load(Ordering::SeqCst) {
            LinkState::Open
        } else {
            LinkState::Closed
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(10);

    #[cfg(windows)]
    fn shell() -> PtySpec {
        PtySpec::new("cmd.exe")
    }
    #[cfg(not(windows))]
    fn shell() -> PtySpec {
        PtySpec::new("/bin/sh")
    }

    #[cfg(windows)]
    const ENTER: &str = "\r";
    #[cfg(not(windows))]
    const ENTER: &str = "\n";

    /// Read from `rx` until the text seen so far contains `needle`.
    ///
    /// ConPTY starts by asking where the cursor is (`ESC [ 6 n`) and holds its
    /// output until the terminal answers. In the app xterm.js answers; here the
    /// test plays the terminal.
    fn wait_for(link: &PtyLink, rx: &mut broadcast::Receiver<RxChunk>, needle: &str) -> String {
        let deadline = Instant::now() + PATIENCE;
        let mut seen = String::new();
        while Instant::now() < deadline {
            match rx.try_recv() {
                Ok(chunk) => {
                    let text = String::from_utf8_lossy(&chunk.bytes).into_owned();
                    if text.contains("[6n") {
                        send(link, "[1;1R");
                    }
                    seen.push_str(&text);
                    if seen.contains(needle) {
                        return seen;
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        panic!("`{needle}` not seen in time, got: {seen:?}");
    }

    fn send(link: &PtyLink, text: &str) {
        link.write(WriteBytes::Plain(text.as_bytes().to_vec()))
            .expect("write to the shell");
    }

    /// Keep answering the terminal's queries until `done` is true, up to
    /// `PATIENCE`. Returns whether `done` became true.
    fn pump_until(
        link: &PtyLink,
        rx: &mut broadcast::Receiver<RxChunk>,
        mut done: impl FnMut() -> bool,
    ) -> bool {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            if done() {
                return true;
            }
            match rx.try_recv() {
                Ok(chunk) => {
                    if String::from_utf8_lossy(&chunk.bytes).contains("\x1b[6n") {
                        send(link, "\x1b[1;1R");
                    }
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        false
    }

    /// Ids of the direct children of `pid`.
    fn children_of(pid: u32) -> Vec<u32> {
        #[cfg(windows)]
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').ProcessId"
                ),
            ])
            .output();
        #[cfg(not(windows))]
        let out = std::process::Command::new("pgrep")
            .args(["-P", &pid.to_string()])
            .output();
        let out = out.expect("list child processes");
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect()
    }

    fn is_alive(pid: u32) -> bool {
        #[cfg(windows)]
        {
            let out = std::process::Command::new("tasklist")
                .args(["/FI", &format!("PID eq {pid}"), "/NH"])
                .output()
                .expect("run tasklist");
            String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .any(|t| t == pid.to_string())
        }
        #[cfg(not(windows))]
        {
            std::path::Path::new(&format!("/proc/{pid}")).exists()
        }
    }

    #[test]
    fn the_exit_code_of_a_shell_that_ends_by_itself_is_reported() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        let mut rx = link.subscribe();
        assert_eq!(link.exit(), None);
        send(&link, &format!("exit 3{ENTER}"));
        assert!(pump_until(&link, &mut rx, || link.exit().is_some()));
        assert_eq!(link.exit(), Some(PtyExit::Code(3)));
        assert_eq!(link.state(), LinkState::Closed);
    }

    #[test]
    fn a_shell_closed_from_outside_has_no_exit_code() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        link.close();
        assert_eq!(link.exit(), Some(PtyExit::Unknown));
    }

    #[test]
    fn closing_twice_is_harmless() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        link.close();
        link.close();
        assert_eq!(link.state(), LinkState::Closed);
    }

    #[test]
    fn closing_ends_the_shell_and_what_runs_in_it_within_two_seconds() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        let mut rx = link.subscribe();
        #[cfg(windows)]
        send(&link, &format!("ping -t 127.0.0.1{ENTER}"));
        #[cfg(not(windows))]
        send(&link, &format!("sleep 600{ENTER}"));
        let shell_pid = link.pid().expect("shell pid");
        let mut kids = Vec::new();
        assert!(pump_until(&link, &mut rx, || {
            kids = children_of(shell_pid);
            !kids.is_empty()
        }));
        let deadline = Instant::now() + Duration::from_secs(2);
        link.close();
        while Instant::now() < deadline
            && (is_alive(shell_pid) || kids.iter().any(|k| is_alive(*k)))
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!is_alive(shell_pid), "the shell is still running");
        for kid in kids {
            assert!(!is_alive(kid), "process {kid} is still running");
        }
    }

    /// The window subscribes after `spawn` returns. What the shell printed in
    /// between must still arrive, including ConPTY's first cursor query, which
    /// holds back all other output until it is answered.
    #[test]
    fn output_printed_before_the_first_subscriber_is_not_lost() {
        let mut spec = shell();
        #[cfg(windows)]
        {
            spec.args = vec!["/c".into(), "echo early-marker".into()];
        }
        #[cfg(not(windows))]
        {
            spec.args = vec!["-c".into(), "echo early-marker".into()];
        }
        let link = PtyLink::spawn(&spec).expect("start the shell");
        std::thread::sleep(Duration::from_millis(500));
        let mut rx = link.subscribe();
        wait_for(&link, &mut rx, "early-marker");
        link.close();
    }

    #[test]
    fn what_is_typed_comes_back_from_the_shell() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        let mut rx = link.subscribe();
        send(&link, &format!("echo serux-pty-ok{ENTER}"));
        wait_for(&link, &mut rx, "serux-pty-ok");
        link.close();
    }

    #[test]
    fn a_running_link_reports_open_and_a_closed_one_refuses_writes() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        assert_eq!(link.state(), LinkState::Open);
        link.close();
        assert_eq!(link.state(), LinkState::Closed);
        let err = link.write(WriteBytes::Plain(b"x".to_vec()));
        assert_eq!(err, Err(LinkError::Closed));
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_reads_the_new_size_after_a_resize() {
        let link = PtyLink::spawn(&shell()).expect("start the shell");
        let mut rx = link.subscribe();
        link.resize(100, 30).expect("resize");
        send(&link, &format!("stty size{ENTER}"));
        wait_for(&link, &mut rx, "30 100");
        link.close();
    }

    #[test]
    fn a_program_that_does_not_exist_is_an_error_not_a_panic() {
        let result = PtyLink::spawn(&PtySpec::new("serux-no-such-program-4f81"));
        match result {
            Err(PtyError::Spawn { program, .. }) => {
                assert_eq!(program, "serux-no-such-program-4f81");
            }
            Err(other) => panic!("wrong error: {other}"),
            Ok(_) => panic!("a missing program must not start"),
        }
    }

    #[test]
    fn the_shell_starts_in_the_directory_it_was_given() {
        let dir = std::env::temp_dir();
        let mut spec = shell();
        spec.cwd = Some(dir.clone());
        let link = PtyLink::spawn(&spec).expect("start the shell");
        let mut rx = link.subscribe();
        #[cfg(windows)]
        send(&link, &format!("cd{ENTER}"));
        #[cfg(not(windows))]
        send(&link, &format!("pwd{ENTER}"));
        let name = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        wait_for(&link, &mut rx, &name);
        link.close();
    }
}
