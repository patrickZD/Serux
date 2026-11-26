//! Why a command text cannot be understood by the lexer (DESIGN.md 4.8.2, AC-159).

use std::fmt;

/// A reason the text is not a command this crate can classify. Every variant
/// means risk `U`, never `R0`: when the lexer does not understand a command it
/// must not guess that the command is harmless.
///
/// Two kinds of reason share this type. Some stop the whole text from being cut
/// into commands (an open quote, a parenthesis); `analyze` returns them as an
/// `Err`. The rest mark one command inside an otherwise cut text (`$(...)`,
/// `eval`, `sh -c`), so the other commands in it are still seen and a
/// forbidden one is not hidden behind an unclear one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    /// A `'` or `"` that is never closed.
    UnterminatedQuote,
    /// A `\` as the last character.
    TrailingBackslash,
    /// A `$(`, backtick, `<(` or `>(` that is never closed.
    UnbalancedSubstitution,
    /// A `(` or `)` outside a substitution: a subshell or a function body.
    Subshell,
    /// A `#` comment. Nothing after it runs, but what it hides is not read.
    Comment,
    /// A separator with no command next to it, such as `a &&` or `; a`.
    EmptyCommand,
    /// A redirect operator with no file after it.
    MissingRedirectTarget,
    /// `$( )` command substitution.
    CommandSubstitution,
    /// A backtick command substitution.
    Backtick,
    /// `<( )` or `>( )` process substitution.
    ProcessSubstitution,
    /// `<<` heredoc or `<<<` here-string.
    Heredoc,
    /// `eval`, `exec`, `source` or `.`: runs text built at run time.
    EvalLike,
    /// A shell given `-c`: runs a string as a command line.
    ShellDashC,
    /// `xargs`: builds commands from input.
    Xargs,
    /// The program name is not literal text (`$CMD`, a glob).
    DynamicProgram,
    /// A leading `NAME=value` that changes how programs are found or loaded.
    DangerousAssignment,
    /// A wrapper (`sudo`, `env`, ...) used with an option this crate does not know.
    UnknownWrapperOption,
    /// A wrapper with nothing left to run after it.
    WrapperWithoutCommand,
    /// More wrappers nested than the limit.
    TooDeep,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::UnterminatedQuote => "a quote is not closed",
            Self::TrailingBackslash => "the text ends in a backslash",
            Self::UnbalancedSubstitution => "a substitution is not closed",
            Self::Subshell => "a subshell or a group is not understood",
            Self::Comment => "a comment hides the rest of the line",
            Self::EmptyCommand => "a separator has no command next to it",
            Self::MissingRedirectTarget => "a redirect has no file after it",
            Self::CommandSubstitution => "command substitution",
            Self::Backtick => "backtick substitution",
            Self::ProcessSubstitution => "process substitution",
            Self::Heredoc => "a heredoc or here-string",
            Self::EvalLike => "eval, exec, source or `.`",
            Self::ShellDashC => "a shell running a command string",
            Self::Xargs => "xargs",
            Self::DynamicProgram => "the program name is not literal text",
            Self::DangerousAssignment => "a variable that changes how programs are found",
            Self::UnknownWrapperOption => "an unknown option of a wrapper command",
            Self::WrapperWithoutCommand => "a wrapper command with nothing to run",
            Self::TooDeep => "wrapper commands nested too deep",
        };
        f.write_str(text)
    }
}

impl std::error::Error for PolicyError {}
