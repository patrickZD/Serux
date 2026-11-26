//! The built-in classification table: data, and how an entry is matched
//! (DESIGN.md 4.8.2, 4.8.6). The entries themselves are in `entries/`.

use serux_types::risk::Risk;

/// What must hold for an entry to apply, besides the program and the words
/// right after it. A condition looks at literal arguments only: if an argument
/// is not literal (`$X`, a glob), what it stands for is unknown, so a condition
/// that needs to see everything (`Lacks`, `PathsUnder`, `Fn`) is not met and the
/// command falls to a more careful entry or to `U`.
#[derive(Debug, Clone, Copy)]
pub enum Cond {
    Always,
    /// None of these options or words is present.
    Lacks(&'static [&'static str]),
    /// At least one is present.
    Has(&'static [&'static str]),
    /// All are present.
    HasAll(&'static [&'static str]),
    /// There is at least one path argument and every one is under these roots.
    PathsUnder(&'static [&'static str]),
    /// Every condition in the list holds.
    All(&'static [Cond]),
    /// A check that needs to see every argument as written, to grant that
    /// something is safe. Not met when an argument is not literal.
    Fn(fn(&[&str]) -> bool),
    /// A check that looks for a danger in the text of the arguments. It runs
    /// whatever the other arguments are: a `$X` or a glob elsewhere cannot hide
    /// a `/*` or an `of=/dev/mmcblk0` that is written out.
    Sees(fn(&[&str]) -> bool),
}

/// One row of the table.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    /// The program, as its last path component.
    pub program: &'static str,
    /// Words that must follow the program, such as `restart` of `systemctl restart`.
    pub sub: &'static [&'static str],
    pub cond: Cond,
    pub risk: Risk,
}

impl Entry {
    pub const fn new(
        program: &'static str,
        sub: &'static [&'static str],
        cond: Cond,
        risk: Risk,
    ) -> Self {
        Self {
            program,
            sub,
            cond,
            risk,
        }
    }

    /// A name for tests: `systemctl restart`.
    #[cfg(test)]
    pub fn name(&self) -> String {
        let mut name = self.program.to_owned();
        for word in self.sub {
            name.push(' ');
            name.push_str(word);
        }
        name
    }

    pub fn is_conditional(&self) -> bool {
        !matches!(self.cond, Cond::Always)
    }
}

/// Arguments after the program and the words an entry names.
pub(crate) struct Args<'a> {
    pub texts: Vec<&'a str>,
    /// Some argument is not literal text.
    pub dynamic: bool,
}

/// Is `pattern` among `args`? A word must be an argument as it is. A long option
/// matches `--opt` and `--opt=value`. A single short option also matches inside a
/// cluster (`-rf` holds `-r`), the wider reading: a condition that looks for a
/// danger must not miss it, and one that looks for safety must not grant it.
pub(crate) fn present(args: &[&str], pattern: &str) -> bool {
    args.iter().any(|arg| {
        if let Some(long) = pattern.strip_prefix("--") {
            return arg
                .strip_prefix("--")
                .is_some_and(|a| a == long || a.starts_with(&format!("{long}=")));
        }
        let single = pattern.len() == 2 && pattern.starts_with('-');
        if single {
            let letter = pattern.chars().nth(1).unwrap_or(' ');
            return arg.len() > 1
                && arg.starts_with('-')
                && !arg.starts_with("--")
                && arg[1..].contains(letter);
        }
        arg == &pattern
    })
}

impl Cond {
    pub(crate) fn holds(&self, args: &Args<'_>) -> bool {
        match self {
            Self::Always => true,
            Self::Lacks(items) => !args.dynamic && !items.iter().any(|p| present(&args.texts, p)),
            Self::Has(items) => items.iter().any(|p| present(&args.texts, p)),
            Self::HasAll(items) => items.iter().all(|p| present(&args.texts, p)),
            Self::PathsUnder(roots) => !args.dynamic && paths_under(&args.texts, roots),
            Self::All(list) => list.iter().all(|c| c.holds(args)),
            Self::Fn(check) => !args.dynamic && check(&args.texts),
            Self::Sees(check) => check(&args.texts),
        }
    }
}

/// True when `path` is absolute, has no `..` and is `root` or inside it.
pub(crate) fn is_under(path: &str, root: &str) -> bool {
    path.starts_with('/')
        && !path.split('/').any(|part| part == "..")
        && (path == root || path.starts_with(&format!("{root}/")))
}

fn paths_under(args: &[&str], roots: &[&str]) -> bool {
    let paths: Vec<&&str> = args.iter().filter(|a| !a.starts_with('-')).collect();
    !paths.is_empty() && paths.iter().all(|p| roots.iter().any(|r| is_under(p, r)))
}
