//! A fake Linux console for tests (plan PD1, T130). Only built for tests and with
//! the `testkit` feature, so the application never contains it.
//!
//! `FakeConsole` is a `ByteLink` in front of a `MemLink`: what a test writes is
//! answered the way a serial Linux shell answers. It echoes typed characters,
//! turns Enter into a new line, runs the commands it was told about, and prints
//! the prompt again. A boot log and a login can be played first.
//!
//! Nothing here is secret-aware on purpose: like a real device it receives the
//! password bytes, and it never echoes them.

use std::sync::{Arc, Mutex, PoisonError};

use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, LinkError, LinkState, MemLink, RxChunk};
use serux_types::secret::WriteBytes;
use tokio::sync::broadcast;

/// What the console is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// No login is needed: the shell prompt is up.
    Shell,
    LoginUser,
    LoginPassword,
    /// A `sudo -S -p` prompt was printed and the shell waits for the password.
    SudoPassword,
}

/// A command that never ends on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hang {
    /// Ctrl+C ends it and the prompt comes back.
    Interruptible,
    /// Ctrl+C does nothing.
    Stuck,
}

struct Command {
    line: String,
    output: String,
    /// What `$?` is after it.
    status: u8,
    hang: Option<Hang>,
}

/// How the console answers `sudo`.
struct SudoCfg {
    password: String,
    /// The terminal echoes what is typed at the password prompt, as one that did not
    /// switch echo off would.
    echoes: bool,
    /// No password is asked for (`NOPASSWD`, or root).
    free: bool,
}

/// A `sudo` that has printed its prompt and waits for the password.
struct PendingSudo {
    prompt: String,
    command: String,
    nonce: String,
    tries: u8,
}

struct Inner {
    phase: Phase,
    prompt: String,
    password: String,
    line: Vec<u8>,
    commands: Vec<Command>,
    sudo: Option<SudoCfg>,
    pending_sudo: Option<PendingSudo>,
    /// A hung command is running.
    running: Option<Hang>,
    /// Break the echo with a new line every this many characters, as a console
    /// that redraws a long line does.
    echo_wrap: Option<usize>,
    col: usize,
}

pub struct FakeConsole {
    link: Arc<MemLink>,
    inner: Mutex<Inner>,
}

const BOOT_LOG: &str = "Starting kernel ...\r\n\r\n\
[    0.000000] Booting Linux on physical CPU 0x0\r\n\
[    0.000000] Linux version 6.1.0 (build@host)\r\n\
[  OK  ] Reached target Multi-User System.\r\n";

impl FakeConsole {
    /// A console that is already at its shell prompt (nothing is printed yet).
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            link: MemLink::new(ConsoleMode::Silent),
            inner: Mutex::new(Inner {
                phase: Phase::Shell,
                prompt: "root@thor:~# ".to_owned(),
                password: "pw".to_owned(),
                line: Vec::new(),
                commands: Vec::new(),
                sudo: None,
                pending_sudo: None,
                running: None,
                echo_wrap: None,
                col: 0,
            }),
        })
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Teach the console a command: what it prints. Its exit status is 0.
    pub fn with_command(self: Arc<Self>, line: &str, output: &str) -> Arc<Self> {
        self.with_status(line, output, 0)
    }

    /// As `with_command`, with the exit status `$?` has afterwards.
    pub fn with_status(self: Arc<Self>, line: &str, output: &str, status: u8) -> Arc<Self> {
        self.inner().commands.push(Command {
            line: line.to_owned(),
            output: output.to_owned(),
            status,
            hang: None,
        });
        self
    }

    /// A command that prints nothing and does not end. With `ignores_interrupt`
    /// even Ctrl+C does not stop it.
    pub fn with_hang(self: Arc<Self>, line: &str, ignores_interrupt: bool) -> Arc<Self> {
        self.with_hang_output(line, ignores_interrupt, "")
    }

    /// As `with_hang`, with `output` printed before it hangs: a command that says
    /// something and then runs on (a pager, `tail -f`).
    pub fn with_hang_output(
        self: Arc<Self>,
        line: &str,
        ignores_interrupt: bool,
        output: &str,
    ) -> Arc<Self> {
        let hang = if ignores_interrupt {
            Hang::Stuck
        } else {
            Hang::Interruptible
        };
        self.inner().commands.push(Command {
            line: line.to_owned(),
            output: output.to_owned(),
            status: 130,
            hang: Some(hang),
        });
        self
    }

    /// Echo with a line break every `cols` characters.
    pub fn with_echo_wrap(self: Arc<Self>, cols: usize) -> Arc<Self> {
        self.inner().echo_wrap = Some(cols);
        self
    }

    /// Require a login with this password before the shell.
    pub fn with_login(self: Arc<Self>, password: &str) -> Arc<Self> {
        let mut inner = self.inner();
        inner.phase = Phase::LoginUser;
        inner.password = password.to_owned();
        drop(inner);
        self
    }

    /// A `sudo -S -p <prompt>` that asks for `password`, not echoing it. It runs the
    /// commands taught with `with_command`, as the shell would after the password.
    pub fn with_sudo(self: Arc<Self>, password: &str) -> Arc<Self> {
        self.inner().sudo = Some(SudoCfg {
            password: password.to_owned(),
            echoes: false,
            free: false,
        });
        self
    }

    /// As `with_sudo`, on a terminal that still echoes what is typed at the prompt.
    pub fn with_echoing_sudo(self: Arc<Self>, password: &str) -> Arc<Self> {
        self.inner().sudo = Some(SudoCfg {
            password: password.to_owned(),
            echoes: true,
            free: false,
        });
        self
    }

    /// A `sudo` that never asks (`NOPASSWD`).
    pub fn with_free_sudo(self: Arc<Self>) -> Arc<Self> {
        self.inner().sudo = Some(SudoCfg {
            password: String::new(),
            echoes: false,
            free: true,
        });
        self
    }

    /// Print the boot log, then the login prompt or the shell prompt.
    pub fn boot(&self) {
        self.link.push_rx(BOOT_LOG.as_bytes());
        self.show_entry_prompt();
    }

    /// Print the prompt the console is waiting at, as after a reconnect.
    pub fn show_entry_prompt(&self) {
        // One lock for both reads: a second `self.inner()` inside the match would wait
        // for the first, which lives until the end of the statement.
        let text = {
            let inner = self.inner();
            match inner.phase {
                Phase::Shell => inner.prompt.clone(),
                Phase::LoginUser => "\r\nthor login: ".to_owned(),
                Phase::LoginPassword => "Password: ".to_owned(),
                Phase::SudoPassword => inner
                    .pending_sudo
                    .as_ref()
                    .map(|p| p.prompt.clone())
                    .unwrap_or_default(),
            }
        };
        self.link.push_rx(text.as_bytes());
    }

    /// Everything written to the console so far, secrets included.
    pub fn written(&self) -> Vec<u8> {
        self.link.written()
    }

    /// Print `text` as if the device said it on its own (a kernel message).
    pub fn say(&self, text: &str) {
        self.link.push_rx(text.as_bytes());
    }

    /// Cut the cable.
    pub fn disconnect(&self) {
        self.link.disconnect();
    }

    fn handle(&self, bytes: &[u8]) {
        for &b in bytes {
            let reply = self.take_byte(b);
            if !reply.is_empty() {
                self.link.push_rx(&reply);
            }
        }
    }

    fn take_byte(&self, b: u8) -> Vec<u8> {
        let mut inner = self.inner();
        match b {
            b'\r' | b'\n' => {
                inner.col = 0;
                if inner.running.is_some() {
                    // A running program gets the line; the shell does not.
                    return b"\r\n".to_vec();
                }
                let line = String::from_utf8_lossy(&std::mem::take(&mut inner.line)).into_owned();
                finish_line(&mut inner, &line).into_bytes()
            }
            0x03 if inner.phase == Phase::SudoPassword => {
                // Ctrl+C at the prompt ends sudo, and with it the whole line.
                inner.line.clear();
                inner.pending_sudo = None;
                inner.phase = Phase::Shell;
                format!("^C\r\n{}", inner.prompt).into_bytes()
            }
            0x15 => {
                // Ctrl+U: the line is cleared. What was echoed is not taken back here.
                inner.line.clear();
                Vec::new()
            }
            0x03 => {
                inner.line.clear();
                match inner.running {
                    Some(Hang::Stuck) => Vec::new(),
                    _ => {
                        inner.running = None;
                        format!("^C\r\n{}", inner.prompt).into_bytes()
                    }
                }
            }
            0x08 | 0x7f => match inner.line.pop() {
                Some(_) if inner.phase != Phase::LoginPassword => b"\x08 \x08".to_vec(),
                _ => Vec::new(),
            },
            _ => {
                inner.line.push(b);
                // A password is not echoed.
                if inner.phase == Phase::LoginPassword {
                    return Vec::new();
                }
                if inner.phase == Phase::SudoPassword
                    && !inner.sudo.as_ref().is_some_and(|s| s.echoes)
                {
                    return Vec::new();
                }
                let mut echo = vec![b];
                inner.col += 1;
                if inner
                    .echo_wrap
                    .is_some_and(|cols| inner.col.is_multiple_of(cols))
                {
                    echo.extend_from_slice(b"\r\n");
                }
                echo
            }
        }
    }
}

/// The text the console prints after Enter on `line`.
fn finish_line(inner: &mut Inner, line: &str) -> String {
    match inner.phase {
        Phase::LoginUser => {
            inner.phase = Phase::LoginPassword;
            "\r\nPassword: ".to_owned()
        }
        Phase::LoginPassword if line == inner.password => {
            inner.phase = Phase::Shell;
            format!(
                "\r\nLast login: Mon Nov 24 09:00:00 on ttyS0\r\n{}",
                inner.prompt
            )
        }
        Phase::LoginPassword => {
            inner.phase = Phase::LoginUser;
            "\r\nLogin incorrect\r\n\r\nthor login: ".to_owned()
        }
        Phase::SudoPassword => finish_sudo_line(inner, line),
        Phase::Shell if sentinel_parts(line).is_some() => run_wrapped(inner, line),
        Phase::Shell => {
            let output = match inner.commands.iter().find(|c| c.line == line) {
                Some(c) => c.output.clone(),
                None if line.is_empty() => String::new(),
                None => format!("sh: {line}: not found\r\n"),
            };
            format!("\r\n{output}{}", inner.prompt)
        }
    }
}

/// The nonce and the command of a line made from the Linux profile's template, if
/// `line` is one: ` printf '\n__SRX_B_%s__\n' N; CMD; printf '\n__SRX_E_%s_%d__\n' N $?`.
fn sentinel_parts(line: &str) -> Option<(String, String)> {
    let re = regex::Regex::new(
        r"^ printf '\\n__SRX_B_%s__\\n' (\w+); (.*); printf '\\n__SRX_E_%s_%d__\\n' (\w+) \$\?$",
    )
    .ok()?;
    let caps = re.captures(line)?;
    (caps[1] == caps[3]).then(|| (caps[1].to_owned(), caps[2].to_owned()))
}

/// What a shell prints for a wrapped command: the begin marker, the output, the
/// end marker with `$?`, then the prompt. A hung command prints only the begin
/// marker and stays running.
fn run_wrapped(inner: &mut Inner, line: &str) -> String {
    let Some((nonce, command)) = sentinel_parts(line) else {
        return String::new();
    };
    let begin = format!("\r\n\r\n__SRX_B_{nonce}__\r\n");
    if let Some((marker_nonce, rest)) = sudo_parts(&command) {
        if let Some(cfg) = inner.sudo.as_ref().filter(|c| !c.free) {
            let _ = cfg;
            // The prompt is printed by sudo after the begin marker, with no line break.
            let prompt = format!("<SRX_SUDO_{marker_nonce}>");
            inner.pending_sudo = Some(PendingSudo {
                prompt: prompt.clone(),
                command: rest,
                nonce,
                tries: 0,
            });
            inner.phase = Phase::SudoPassword;
            return format!("{begin}{prompt}");
        }
        return finish_wrapped(inner, &nonce, &rest, &begin);
    }
    finish_wrapped(inner, &nonce, &command, &begin)
}

/// Enter at the sudo prompt: the right password runs the command, a wrong one asks
/// again, and the third wrong one ends sudo with a failure status.
fn finish_sudo_line(inner: &mut Inner, line: &str) -> String {
    let Some(mut pending) = inner.pending_sudo.take() else {
        inner.phase = Phase::Shell;
        return inner.prompt.clone();
    };
    let right = inner.sudo.as_ref().is_some_and(|s| s.password == line);
    if right {
        inner.phase = Phase::Shell;
        let begin = "\r\n";
        return finish_wrapped(inner, &pending.nonce, &pending.command, begin);
    }
    pending.tries += 1;
    if pending.tries >= 3 {
        inner.phase = Phase::Shell;
        let nonce = pending.nonce;
        return format!(
            "\r\nsudo: 3 incorrect password attempts\r\n\r\n__SRX_E_{nonce}_1__\r\n{}",
            inner.prompt
        );
    }
    let again = format!("\r\nSorry, try again.\r\n{}", pending.prompt);
    inner.pending_sudo = Some(pending);
    again
}

/// The nonce of the prompt and the command inside `sudo -S -p "$(printf
/// '<SRX_SUDO_%s>' N)" [--] CMD`, as `sudo::rewrite_for_echo` writes it.
fn sudo_parts(command: &str) -> Option<(String, String)> {
    let re = regex::Regex::new(r#"^sudo -S -p "\$\(printf '<SRX_SUDO_%s>' (\w+)\)" (?:-- )?(.*)$"#)
        .ok()?;
    let caps = re.captures(command)?;
    Some((caps[1].to_owned(), caps[2].to_owned()))
}

/// What the shell prints once `command` runs: its output, the end marker, the prompt.
fn finish_wrapped(inner: &mut Inner, nonce: &str, command: &str, begin: &str) -> String {
    let found = inner.commands.iter().find(|c| c.line == command);
    let (output, status) = match found {
        Some(c) => (c.output.clone(), c.status),
        None => (format!("sh: {command}: not found\r\n"), 127),
    };
    if let Some(hang) = found.and_then(|c| c.hang) {
        inner.running = Some(hang);
        return format!("{begin}{output}");
    }
    format!(
        "{begin}{output}\r\n__SRX_E_{nonce}_{status}__\r\n{}",
        inner.prompt
    )
}

impl ByteLink for FakeConsole {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        let data = bytes.as_slice().to_vec();
        self.link.write(bytes)?;
        self.handle(&data);
        Ok(())
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.link.subscribe()
    }

    fn state(&self) -> LinkState {
        self.link.state()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ConsoleState, Profile, StateMachine};

    /// A console and a state machine reading what it says.
    struct Rig {
        console: Arc<FakeConsole>,
        rx: broadcast::Receiver<RxChunk>,
        machine: StateMachine,
        clock: u64,
        text: String,
    }

    impl Rig {
        fn new(console: Arc<FakeConsole>) -> Self {
            let rx = console.subscribe();
            let machine = StateMachine::new(Profile::linux_posix().expect("profile"));
            Self {
                console,
                rx,
                machine,
                clock: 0,
                text: String::new(),
            }
        }

        /// Feed everything the console has said to the machine.
        fn settle(&mut self) -> ConsoleState {
            while let Ok(chunk) = self.rx.try_recv() {
                self.clock += 50;
                self.text.push_str(&String::from_utf8_lossy(&chunk.bytes));
                self.machine.feed(&chunk.bytes, self.clock);
            }
            self.machine.state()
        }

        fn type_line(&mut self, text: &str) -> ConsoleState {
            let line = format!("{text}\r");
            self.console
                .write(WriteBytes::Plain(line.into_bytes()))
                .expect("write");
            self.settle()
        }
    }

    fn console() -> Arc<FakeConsole> {
        FakeConsole::new()
            .with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n")
            .with_login("hunter2")
    }

    #[test]
    fn fake_console_boot_login_and_a_command_drive_the_state_machine() {
        let mut rig = Rig::new(console());
        rig.console.boot();
        assert_eq!(rig.settle(), ConsoleState::LoginPrompt);
        assert_eq!(rig.type_line("root"), ConsoleState::CredentialPrompt);
        assert_eq!(rig.type_line("hunter2"), ConsoleState::ShellIdle);
        assert_eq!(rig.type_line("uname -a"), ConsoleState::ShellIdle);
        assert!(rig.text.contains("Linux thor 6.1.0 aarch64"));
    }

    #[test]
    fn fake_console_a_wrong_password_goes_back_to_the_login_prompt() {
        let mut rig = Rig::new(console());
        rig.console.show_entry_prompt();
        rig.settle();
        rig.type_line("root");
        assert_eq!(rig.type_line("nope"), ConsoleState::LoginPrompt);
        assert!(rig.text.contains("Login incorrect"));
    }

    #[test]
    fn fake_console_never_echoes_the_password() {
        let mut rig = Rig::new(console());
        rig.console.show_entry_prompt();
        rig.type_line("root");
        rig.type_line("hunter2");
        assert!(!rig.text.contains("hunter2"));
    }

    #[test]
    fn fake_console_echoes_typing_and_an_unknown_command_is_not_found() {
        let mut rig = Rig::new(FakeConsole::new());
        rig.settle();
        rig.console
            .write(WriteBytes::Plain(b"nonsense".to_vec()))
            .expect("write");
        rig.settle();
        assert!(rig.text.ends_with("nonsense"));
        rig.type_line("");
        assert!(rig.text.contains("sh: nonsense: not found"));
    }

    #[test]
    fn fake_console_backspace_and_interrupt_are_answered() {
        let mut rig = Rig::new(FakeConsole::new());
        rig.console
            .write(WriteBytes::Plain(b"ab\x7f".to_vec()))
            .expect("write");
        rig.settle();
        assert!(rig.text.ends_with("ab\x08 \x08"));
        rig.console
            .write(WriteBytes::Plain(vec![0x03]))
            .expect("write");
        assert_eq!(rig.settle(), ConsoleState::ShellIdle);
        assert!(rig.text.contains("^C"));
    }

    #[test]
    fn fake_console_records_what_was_written_and_stops_when_the_cable_is_pulled() {
        let console = FakeConsole::new();
        console
            .write(WriteBytes::Plain(b"ls\r".to_vec()))
            .expect("write");
        assert_eq!(console.written(), b"ls\r");
        console.disconnect();
        assert_eq!(console.state(), LinkState::Closed);
        assert!(console.write(WriteBytes::Plain(b"x".to_vec())).is_err());
    }
}
