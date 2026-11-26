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
}

struct Command {
    line: String,
    output: String,
}

struct Inner {
    phase: Phase,
    prompt: String,
    password: String,
    line: Vec<u8>,
    commands: Vec<Command>,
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
            }),
        })
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Teach the console a command: what it prints.
    pub fn with_command(self: Arc<Self>, line: &str, output: &str) -> Arc<Self> {
        self.inner().commands.push(Command {
            line: line.to_owned(),
            output: output.to_owned(),
        });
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
                let line = String::from_utf8_lossy(&std::mem::take(&mut inner.line)).into_owned();
                finish_line(&mut inner, &line).into_bytes()
            }
            0x03 => {
                inner.line.clear();
                format!("^C\r\n{}", inner.prompt).into_bytes()
            }
            0x08 | 0x7f => match inner.line.pop() {
                Some(_) if inner.phase != Phase::LoginPassword => b"\x08 \x08".to_vec(),
                _ => Vec::new(),
            },
            _ => {
                inner.line.push(b);
                // A password is not echoed.
                if inner.phase == Phase::LoginPassword {
                    Vec::new()
                } else {
                    vec![b]
                }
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
