//! What the lexer produces: simple commands with their redirects (DESIGN.md 4.8.2).

use crate::error::PolicyError;

/// One word of a command line, after quotes and escapes are removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub text: String,
    /// The shell would change this word before using it: a `$` expansion, an
    /// unquoted `*`, `?`, `[` or `{`, or a leading `~`. The text is then not
    /// what runs, so a rule that matches on it must not trust it.
    pub dynamic: bool,
}

impl Word {
    pub fn literal(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            dynamic: false,
        }
    }
}

/// What follows a command on the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connector {
    /// `;` or a line break.
    Seq,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `|`
    Pipe,
    /// `&`: the command runs in the background.
    Background,
}

/// A redirect that names a file, or one that does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirOp {
    /// `>` or `1>`
    Out,
    /// `>>`
    Append,
    /// `2>`
    ErrOut,
    /// `2>>`
    ErrAppend,
    /// `&>` or `>& file`: both streams to a file.
    AllOut,
    /// `&>>`
    AllAppend,
    /// `<`
    In,
    /// `2>&1`, `>&2`, `>&-`: joins streams, writes no file.
    Dup,
}

impl RedirOp {
    /// True when the redirect writes to the file it names.
    pub fn writes_file(self) -> bool {
        !matches!(self, Self::In | Self::Dup)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub op: RedirOp,
    /// The file. `None` only for `Dup`.
    pub target: Option<Word>,
}

/// A command a program was started through; what is left is the command it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapper {
    /// Raises the risk floor to R1 (DESIGN.md 4.8.2).
    Sudo,
    /// `env VAR=x`, or a leading `VAR=x`.
    Env,
    Timeout,
    Nice,
    Ionice,
    Stdbuf,
    /// Leaves the terminal and keeps running: raises the floor to R1 (DESIGN.md 4.8.6).
    Nohup,
}

/// One simple command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The program and its arguments, wrappers removed.
    pub argv: Vec<Word>,
    pub redirects: Vec<Redirect>,
    /// The wrappers that were removed, outermost first.
    pub wrappers: Vec<Wrapper>,
    /// What follows this command on the line; `None` for the last one.
    pub then: Option<Connector>,
    /// Set when this command is not understood: its risk is `U` whatever else
    /// it holds. The other commands of the line are still listed.
    pub unclassifiable: Option<PolicyError>,
}

impl Command {
    pub(crate) fn empty() -> Self {
        Self {
            argv: Vec::new(),
            redirects: Vec::new(),
            wrappers: Vec::new(),
            then: None,
            unclassifiable: None,
        }
    }

    /// Keeps the first reason; a command is `U` for one reason as much as for three.
    pub(crate) fn mark(&mut self, why: PolicyError) {
        self.unclassifiable.get_or_insert(why);
    }

    pub(crate) fn is_blank(&self) -> bool {
        self.argv.is_empty() && self.redirects.is_empty()
    }

    /// The program name, when there is one.
    pub fn program(&self) -> Option<&str> {
        self.argv.first().map(|w| w.text.as_str())
    }

    /// True when a wrapper raises the floor to R1.
    pub fn has_risk_floor(&self) -> bool {
        self.wrappers
            .iter()
            .any(|w| matches!(w, Wrapper::Sudo | Wrapper::Nohup))
    }
}
