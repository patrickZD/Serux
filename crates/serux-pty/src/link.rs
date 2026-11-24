//! `PtyLink`: one shell on a pseudo terminal, as a `ByteLink` (DESIGN.md
//! 4.17.2, ADR-0049).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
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

/// Lock a mutex, recovering the data if another thread panicked while holding
/// it. The guarded values are plain handles, so they stay usable.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct PtyLink {
    tx: broadcast::Sender<RxChunk>,
    open: Arc<AtomicBool>,
    /// Dropped by `close`, which closes the pseudo terminal.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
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
        start_reader(reader, tx.clone(), open.clone())?;
        Ok(Arc::new(Self {
            tx,
            open,
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            child: Mutex::new(child),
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

    /// End the shell and release the pseudo terminal. Safe to call twice.
    /// T97 refines this: wait for a clean exit, then force.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
        // Child first, then the terminal: the reader ends when the terminal
        // closes, and it is not joined because a blocked read may outlive us.
        let _ = lock(&self.child).kill();
        lock(&self.writer).take();
        lock(&self.master).take();
    }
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
                        // `send` fails only when nobody is subscribed.
                        let _ = tx.send(RxChunk {
                            ts: OffsetDateTime::now_utc(),
                            bytes: Arc::from(&buf[..n]),
                        });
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
