//! R1: changes to the running state that can be undone and do not touch boot or the link.

use serux_types::risk::Risk;

use super::{always, checks};
use crate::table::{Cond, Entry};

const fn change(program: &'static str) -> Entry {
    always(program, Risk::R1)
}

const fn when(program: &'static str, cond: Cond) -> Entry {
    Entry::new(program, &[], cond, Risk::R1)
}

const fn sub(program: &'static str, words: &'static [&'static str], cond: Cond) -> Entry {
    Entry::new(program, words, cond, Risk::R1)
}

/// Where a file may be touched and stay R1: it goes with the next reboot or login.
pub(crate) const SCRATCH: &[&str] = &["/tmp", "/var/tmp", "/run/user"];

/// Holds when every argument is literal text. A name that is read from a variable
/// may be `sshd` or process 1, which are R2, so the command is not R1 then.
const NO_UNKNOWN_ARGS: Cond = Cond::Lacks(&[]);

const IP_CHANGES: &[&str] = &["add", "del", "delete", "change", "replace"];

pub(super) const R1: &[Entry] = &[
    // Services that are not the link or the login (those are R2, earlier in the table).
    sub("systemctl", &["restart"], NO_UNKNOWN_ARGS),
    sub("systemctl", &["start"], NO_UNKNOWN_ARGS),
    sub("systemctl", &["stop"], NO_UNKNOWN_ARGS),
    sub("systemctl", &["reload"], NO_UNKNOWN_ARGS),
    sub("systemctl", &["try-restart"], NO_UNKNOWN_ARGS),
    // Modules, without the force that can leave the kernel half-loaded.
    when("modprobe", Cond::Lacks(&["-f", "--force"])),
    when("insmod", Cond::Lacks(&["-f", "--force"])),
    when("rmmod", Cond::Lacks(&["-f", "--force"])),
    // Files, only where they do not last.
    change("touch"),
    change("mkdir"),
    when("cp", Cond::PathsUnder(SCRATCH)),
    when("mv", Cond::PathsUnder(SCRATCH)),
    when(
        "rm",
        Cond::All(&[
            Cond::Lacks(&["-r", "-R", "--recursive"]),
            Cond::PathsUnder(SCRATCH),
        ]),
    ),
    // Processes. The ones that hold the system up are R2, earlier.
    when("kill", NO_UNKNOWN_ARGS),
    when("pkill", NO_UNKNOWN_ARGS),
    when("killall", NO_UNKNOWN_ARGS),
    when("sysctl", Cond::Fn(checks::sysctl_sets_vm_or_net)),
    // Network: the changes that are not on the way to cutting the link (`flush`,
    // `down` and routes are R2, earlier).
    sub("ip", &["addr"], Cond::Has(IP_CHANGES)),
    sub("ip", &["address"], Cond::Has(IP_CHANGES)),
    sub(
        "ip",
        &["link"],
        Cond::Has(&["set", "add", "del", "delete", "change"]),
    ),
    sub("ip", &["neigh"], Cond::Has(IP_CHANGES)),
    sub("ip", &["neighbor"], Cond::Has(IP_CHANGES)),
    when("ifconfig", Cond::Has(&["up", "down"])),
    when("dmesg", Cond::Has(&["-c", "-C", "--clear"])),
];
