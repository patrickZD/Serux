//! The built-in table (DESIGN.md 4.8.6), as `const` data. One file per level.
//!
//! Order matters for one thing only: when two entries match a command equally
//! well, the one that comes first wins. A level above comes first (R3, R2, R1,
//! R0), so a command that is both a read and something worse is the worse.
//! `lookup` explains the rest of the rule.

mod checks;
mod more_checks;
mod r0;
mod r1;
mod r2;
mod r3;

use serux_types::risk::Risk;

use crate::table::{Args, Entry};

/// R3, R2, R1, R0 in that order.
pub fn all() -> impl Iterator<Item = &'static Entry> {
    r3::R3
        .iter()
        .chain(r2::R2.iter())
        .chain(r1::R1.iter())
        .chain(r0::R0.iter())
}

/// How many entries the table has. DESIGN.md 4.8.6 states the same number; a
/// test compares the two.
pub fn count() -> usize {
    all().count()
}

/// The entry that judges `program args...`, with its place in `all()`.
///
/// Among the entries whose program and following words match and whose condition
/// holds, the one with the most words wins (`systemctl restart` over
/// `systemctl`); then one with a condition over one without (`cp` into `/tmp`
/// over any `cp`); then the one that comes first. `None` means the program is
/// not in the table: risk `U`.
pub(crate) fn lookup(program: &str, args: &Args<'_>) -> Option<(usize, &'static Entry)> {
    all()
        .enumerate()
        .filter(|(_, e)| {
            e.program == program && words_follow(e, args) && e.cond.holds(&rest(e, args))
        })
        .max_by_key(|(index, e)| (e.sub.len(), e.is_conditional(), usize::MAX - index))
}

fn words_follow(entry: &Entry, args: &Args<'_>) -> bool {
    args.texts.len() >= entry.sub.len() && entry.sub.iter().zip(&args.texts).all(|(w, a)| w == a)
}

/// The arguments left after the words the entry names.
fn rest<'a>(entry: &Entry, args: &Args<'a>) -> Args<'a> {
    Args {
        texts: args.texts[entry.sub.len()..].to_vec(),
        dynamic: args.dynamic,
    }
}

/// An entry that is the same for every use of the program.
const fn always(program: &'static str, risk: Risk) -> Entry {
    Entry::new(program, &[], crate::table::Cond::Always, risk)
}

/// The words of entry `index` of `all()` as a person reads them, such as
/// `systemctl restart`. What a "don't ask again" rule is made from.
pub fn label(index: usize) -> Option<String> {
    let entry = all().nth(index)?;
    let mut text = entry.program.to_owned();
    for word in entry.sub {
        text.push(' ');
        text.push_str(word);
    }
    Some(text)
}
