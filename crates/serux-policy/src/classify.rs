//! Risk of a command line (DESIGN.md 4.8.2): each command by the table, the
//! files it writes, and the wrappers it ran through; the line is the highest of
//! its commands. Nothing here can lower a level: no configuration reaches this
//! code, so the table is a floor (RL-14).

use serux_types::risk::Risk;

use crate::command::{Command, Connector};
use crate::entries;
use crate::error::PolicyError;
use crate::paths;
use crate::table::Args;
use crate::{analyze, Wrapper};

/// Programs that run what they read as a program: a pipe into one is R2 (DESIGN.md 4.8.6).
const INTERPRETERS: [&str; 11] = [
    "sh", "bash", "dash", "zsh", "ksh", "ash", "python", "python2", "python3", "perl", "ruby",
];

/// Leading options that may stand before the object of these programs
/// (`ip -s link`, `systemctl --no-pager status`). They do not change what runs.
fn leading_options(program: &str) -> &'static [&'static str] {
    match program {
        "ip" => &[
            "-s",
            "-j",
            "-4",
            "-6",
            "-o",
            "-d",
            "-br",
            "-c",
            "-json",
            "-details",
            "-stats",
            "-statistics",
            "-brief",
            "-color",
            "-p",
            "-pretty",
        ],
        "systemctl" => &["--no-pager", "--no-legend", "-l", "--full", "--quiet", "-q"],
        _ => &[],
    }
}

/// Why one command has its risk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRisk {
    pub risk: Risk,
    /// The place in `entries::all()` of the entry that judged the program;
    /// `None` when the program is not in the table.
    pub entry: Option<usize>,
    /// The command was not understood.
    pub not_understood: Option<PolicyError>,
    /// The worst file the command writes with a redirect, if it writes any.
    pub redirect: Option<Risk>,
    /// A wrapper raised it to R1 (`sudo`, `nohup`).
    pub raised_by_wrapper: bool,
    /// The command is the end of a pipe and reads a program from it.
    pub piped_into_interpreter: bool,
}

/// The risk of a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    pub risk: Risk,
    pub commands: Vec<CommandRisk>,
    /// Set when the text could not be cut into commands at all: the line is `U`.
    pub unparsed: Option<PolicyError>,
}

/// `mkfs.ext4` and its kin are all `mkfs`.
fn table_name(program: &str) -> &str {
    let base = program.rsplit('/').next().unwrap_or(program);
    if base.starts_with("mkfs.") {
        "mkfs"
    } else {
        base
    }
}

fn table_risk(cmd: &Command) -> (Risk, Option<usize>) {
    let Some(program) = cmd.program() else {
        // Only redirects: `> file` writes nothing by itself; the file is judged below.
        return (Risk::R0, None);
    };
    let name = table_name(program);
    let skip = leading_options(name);
    let rest = cmd.argv.iter().skip(1);
    let mut texts = Vec::new();
    let mut skipping = true;
    for word in rest {
        if skipping && !word.dynamic && skip.contains(&word.text.as_str()) {
            continue;
        }
        skipping = false;
        texts.push(word.text.as_str());
    }
    let args = Args {
        texts,
        dynamic: cmd.argv.iter().skip(1).any(|w| w.dynamic),
    };
    match entries::lookup(name, &args) {
        Some((index, entry)) => (entry.risk, Some(index)),
        None => (Risk::U, None),
    }
}

fn redirect_risk(cmd: &Command) -> Option<Risk> {
    cmd.redirects
        .iter()
        .filter(|r| r.op.writes_file())
        .filter_map(|r| r.target.as_ref())
        .map(paths::write_risk)
        .max()
}

/// The risk of one command.
pub fn classify_command(cmd: &Command) -> CommandRisk {
    let (table, entry) = table_risk(cmd);
    let redirect = redirect_risk(cmd);
    let raised = cmd
        .wrappers
        .iter()
        .any(|w| matches!(w, Wrapper::Sudo | Wrapper::Nohup));
    let mut risk = table;
    if cmd.unclassifiable.is_some() {
        risk = risk.max(Risk::U);
    }
    if raised {
        risk = risk.max(Risk::R1);
    }
    if let Some(written) = redirect {
        // A file written is at least R1, even `/dev/null`'s neighbour; `/dev/null` is R0 and changes nothing.
        risk = risk.max(written);
    }
    CommandRisk {
        risk,
        entry,
        not_understood: cmd.unclassifiable,
        redirect,
        raised_by_wrapper: raised,
        piped_into_interpreter: false,
    }
}

fn is_interpreter(cmd: &Command) -> bool {
    cmd.program()
        .map(|p| p.rsplit('/').next().unwrap_or(p))
        .is_some_and(|name| INTERPRETERS.contains(&name))
}

/// A classification a console profile adds (DESIGN.md 4.6.1). It can raise the
/// risk of a command and never lower it (RL-14): the result for a command is the
/// higher of the table's and every matching rule's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRule {
    pub program: String,
    /// Words that must follow the program, such as `restart`.
    pub sub: Vec<String>,
    pub risk: Risk,
}

impl ProfileRule {
    fn matches(&self, cmd: &Command) -> bool {
        let Some(program) = cmd.program() else {
            return false;
        };
        table_name(program) == self.program
            && self.sub.len() < cmd.argv.len()
            && self
                .sub
                .iter()
                .zip(cmd.argv.iter().skip(1))
                .all(|(want, word)| !word.dynamic && *want == word.text)
    }
}

/// The risk of a command line (DESIGN.md 4.8.2). Text that cannot be read is `U`.
pub fn classify(input: &str) -> Classification {
    classify_with(input, &[])
}

/// As `classify`, with the rules of a console profile. They only raise.
pub fn classify_with(input: &str, profile: &[ProfileRule]) -> Classification {
    let commands = match analyze(input) {
        Ok(commands) => commands,
        Err(why) => {
            return Classification {
                risk: Risk::U,
                commands: Vec::new(),
                unparsed: Some(why),
            }
        }
    };
    let mut judged: Vec<CommandRisk> = commands.iter().map(classify_command).collect();
    for (risk, cmd) in judged.iter_mut().zip(&commands) {
        for rule in profile.iter().filter(|r| r.matches(cmd)) {
            risk.risk = risk.risk.max(rule.risk);
        }
    }
    for i in 1..commands.len() {
        let after_pipe = commands[i - 1].then == Some(Connector::Pipe);
        if after_pipe && is_interpreter(&commands[i]) {
            judged[i].risk = judged[i].risk.max(Risk::R2);
            judged[i].piped_into_interpreter = true;
        }
    }
    // An empty line is no command: it is not R0, which would say it was read and found harmless.
    let risk = judged.iter().map(|c| c.risk).max().unwrap_or(Risk::U);
    Classification {
        risk,
        commands: judged,
        unparsed: None,
    }
}
