//! Takes `sudo`, `env`, `timeout`, `nice`, `ionice`, `stdbuf` and `nohup` off the
//! front of a command so the program they start is the one that is judged
//! (DESIGN.md 4.8.2 and 4.8.6). An option the crate does not know makes the
//! command `U`; it is never skipped on a guess.

use crate::command::{Command, Word, Wrapper};
use crate::error::PolicyError;

/// How many wrappers may be nested before the command is refused.
pub const MAX_WRAPPER_DEPTH: usize = 4;

/// Programs that run a command string when given `-c`.
const SHELLS: [&str; 8] = ["sh", "bash", "dash", "zsh", "ksh", "ash", "csh", "fish"];

/// A leading `NAME=value` with one of these names changes which program runs or
/// how it loads, so it is not a plain environment setting.
fn is_dangerous_name(name: &str) -> bool {
    name.starts_with("LD_")
        || matches!(
            name,
            "PATH"
                | "IFS"
                | "BASH_ENV"
                | "ENV"
                | "SHELLOPTS"
                | "BASHOPTS"
                | "PROMPT_COMMAND"
                | "GLOBIGNORE"
        )
}

impl Wrapper {
    fn named(program: &str) -> Option<Self> {
        match program {
            "sudo" => Some(Self::Sudo),
            "env" => Some(Self::Env),
            "timeout" => Some(Self::Timeout),
            "nice" => Some(Self::Nice),
            "ionice" => Some(Self::Ionice),
            "stdbuf" => Some(Self::Stdbuf),
            "nohup" => Some(Self::Nohup),
            _ => None,
        }
    }
}

/// The last part of a path: `/usr/bin/sudo` is `sudo`.
fn base_name(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

pub(crate) fn strip(cmd: &mut Command) {
    if let Err(why) = strip_all(cmd) {
        cmd.mark(why);
    }
}

fn strip_all(cmd: &mut Command) -> Result<(), PolicyError> {
    let mut depth = 0;
    loop {
        take_assignments(cmd)?;
        let Some(first) = cmd.argv.first() else {
            return if cmd.wrappers.is_empty() {
                Ok(())
            } else {
                Err(PolicyError::WrapperWithoutCommand)
            };
        };
        if first.dynamic {
            return Err(PolicyError::DynamicProgram);
        }
        let Some(kind) = Wrapper::named(base_name(&first.text)) else {
            return check_program(cmd);
        };
        depth += 1;
        if depth > MAX_WRAPPER_DEPTH {
            return Err(PolicyError::TooDeep);
        }
        let skip = skip_options(kind, &cmd.argv)?;
        if skip >= cmd.argv.len() {
            return alone(cmd, kind);
        }
        cmd.argv.drain(..skip);
        cmd.wrappers.push(kind);
    }
}

/// `env` and `nice` with no command print something and run nothing: they stay
/// as the command, and the table decides. Any other wrapper needs a command.
fn alone(cmd: &mut Command, kind: Wrapper) -> Result<(), PolicyError> {
    match kind {
        Wrapper::Env | Wrapper::Nice => {
            cmd.argv.truncate(1);
            Ok(())
        }
        _ => Err(PolicyError::WrapperWithoutCommand),
    }
}

/// The name in `NAME=value`, when the word is an assignment.
fn assignment_name(text: &str) -> Option<&str> {
    let (name, _) = text.split_once('=')?;
    let mut chars = name.chars();
    let starts = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    (starts && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some(name)
}

fn take_assignments(cmd: &mut Command) -> Result<(), PolicyError> {
    let mut taken = 0;
    while let Some(name) = cmd.argv.get(taken).and_then(|w| assignment_name(&w.text)) {
        if is_dangerous_name(name) {
            return Err(PolicyError::DangerousAssignment);
        }
        taken += 1;
    }
    if taken > 0 {
        cmd.argv.drain(..taken);
        cmd.wrappers.push(Wrapper::Env);
    }
    Ok(())
}

/// What the program left after the wrappers is, if it runs built text.
fn check_program(cmd: &Command) -> Result<(), PolicyError> {
    let Some(program) = cmd.program() else {
        return Ok(());
    };
    let base = base_name(program);
    if matches!(program, "eval" | "exec" | "source" | ".") {
        return Err(PolicyError::EvalLike);
    }
    if base == "xargs" {
        return Err(PolicyError::Xargs);
    }
    if SHELLS.contains(&base) && cmd.argv[1..].iter().any(|w| is_dash_c(&w.text)) {
        return Err(PolicyError::ShellDashC);
    }
    Ok(())
}

/// `-c`, or a short-option cluster holding `c` such as `-lc`.
fn is_dash_c(arg: &str) -> bool {
    arg.starts_with('-') && !arg.starts_with("--") && arg[1..].contains('c')
}

// --- the options of each wrapper ---------------------------------------------

type Skip = Result<usize, PolicyError>;

fn skip_options(kind: Wrapper, argv: &[Word]) -> Skip {
    match kind {
        Wrapper::Sudo => skip_sudo(argv),
        Wrapper::Env => skip_env(argv),
        Wrapper::Timeout => skip_timeout(argv),
        Wrapper::Nice => skip_nice(argv),
        Wrapper::Ionice => skip_ionice(argv),
        Wrapper::Stdbuf => skip_stdbuf(argv),
        Wrapper::Nohup => match argv.get(1) {
            Some(w) if w.text.starts_with('-') => Err(PolicyError::UnknownWrapperOption),
            _ => Ok(1),
        },
    }
}

fn unknown<T>() -> Result<T, PolicyError> {
    Err(PolicyError::UnknownWrapperOption)
}

/// The text of the word at `i`, when it is there, literal, and passes `valid`.
fn operand(argv: &[Word], i: usize, valid: fn(&str) -> bool) -> Result<(), PolicyError> {
    match argv.get(i) {
        Some(w) if !w.dynamic && valid(&w.text) => Ok(()),
        _ => unknown(),
    }
}

fn is_option(w: &Word) -> bool {
    w.text.len() > 1 && w.text.starts_with('-')
}

fn any_text(s: &str) -> bool {
    !s.is_empty()
}

fn is_int(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn is_signal(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric())
}

/// `5`, `1.5`, `10m`, `2s`: digits, an optional fraction, an optional unit.
fn is_duration(s: &str) -> bool {
    let body = s.strip_suffix(['s', 'm', 'h', 'd']).unwrap_or(s);
    let (whole, fraction) = body
        .split_once('.')
        .map_or((body, None), |(w, f)| (w, Some(f)));
    is_digits(whole) && fraction.is_none_or(is_digits)
}

/// `L` or a size such as `0`, `4K`.
fn is_buffer_mode(s: &str) -> bool {
    s == "L" || is_digits(s.strip_suffix(['K', 'M', 'G']).unwrap_or(s))
}

fn skip_sudo(argv: &[Word]) -> Skip {
    let mut i = 1;
    while let Some(w) = argv.get(i) {
        if w.text == "--" {
            return Ok(i + 1);
        }
        if !is_option(w) {
            break;
        }
        if w.dynamic || w.text.starts_with("--") {
            return unknown();
        }
        i = sudo_cluster(argv, i)?;
    }
    Ok(i)
}

/// A cluster such as `-nE`, or `-u root`. Returns the index after it.
fn sudo_cluster(argv: &[Word], i: usize) -> Skip {
    let flags: Vec<char> = argv[i].text.chars().skip(1).collect();
    for (k, c) in flags.iter().enumerate() {
        match c {
            'n' | 'E' | 'H' | 'S' => {}
            'u' if k + 1 == flags.len() => {
                operand(argv, i + 1, any_text)?;
                return Ok(i + 2);
            }
            _ => return unknown(),
        }
    }
    Ok(i + 1)
}

fn skip_env(argv: &[Word]) -> Skip {
    let mut i = 1;
    while let Some(w) = argv.get(i) {
        match w.text.as_str() {
            "-i" | "-" => i += 1,
            "-u" => {
                operand(argv, i + 1, any_text)?;
                i += 2;
            }
            "--" => {
                i += 1;
                break;
            }
            _ if is_option(w) => return unknown(),
            _ => break,
        }
    }
    while let Some(name) = argv.get(i).and_then(|w| assignment_name(&w.text)) {
        if is_dangerous_name(name) {
            return Err(PolicyError::DangerousAssignment);
        }
        i += 1;
    }
    Ok(i)
}

fn skip_timeout(argv: &[Word]) -> Skip {
    let mut i = 1;
    loop {
        match argv.get(i).map(|w| w.text.as_str()) {
            Some("-s") => {
                operand(argv, i + 1, is_signal)?;
                i += 2;
            }
            Some("-k") => {
                operand(argv, i + 1, is_duration)?;
                i += 2;
            }
            Some(_) if is_option(&argv[i]) => return unknown(),
            _ => break,
        }
    }
    let Some(duration) = argv.get(i) else {
        return Ok(i);
    };
    if duration.dynamic || !is_duration(&duration.text) {
        return unknown();
    }
    Ok(i + 1)
}

fn skip_nice(argv: &[Word]) -> Skip {
    let mut i = 1;
    while let Some(w) = argv.get(i) {
        if w.text == "-n" {
            operand(argv, i + 1, is_int)?;
            i += 2;
        } else if is_option(w) && is_int(&w.text) && !w.dynamic {
            i += 1;
        } else if is_option(w) {
            return unknown();
        } else {
            break;
        }
    }
    Ok(i)
}

fn skip_ionice(argv: &[Word]) -> Skip {
    let mut i = 1;
    while let Some(w) = argv.get(i) {
        match w.text.as_str() {
            "-c" | "-n" => {
                operand(argv, i + 1, is_digits)?;
                i += 2;
            }
            "-t" => i += 1,
            _ if is_option(w) => return unknown(),
            _ => break,
        }
    }
    Ok(i)
}

fn skip_stdbuf(argv: &[Word]) -> Skip {
    let mut i = 1;
    while let Some(w) = argv.get(i) {
        let text = w.text.as_str();
        let stream = text.len() >= 2 && matches!(&text[..2], "-i" | "-o" | "-e");
        if !is_option(w) {
            break;
        }
        if !stream || w.dynamic {
            return unknown();
        }
        if text.len() == 2 {
            operand(argv, i + 1, is_buffer_mode)?;
            i += 2;
        } else if is_buffer_mode(&text[2..]) {
            i += 1;
        } else {
            return unknown();
        }
    }
    Ok(i)
}
