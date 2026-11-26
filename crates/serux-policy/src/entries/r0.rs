//! R0: reads. Nothing that lasts, and not the running state, changes.

use serux_types::risk::Risk;

use super::{always, checks};
use crate::table::{Cond, Entry};

const fn read(program: &'static str) -> Entry {
    always(program, Risk::R0)
}

const fn when(program: &'static str, cond: Cond) -> Entry {
    Entry::new(program, &[], cond, Risk::R0)
}

const fn sub(program: &'static str, words: &'static [&'static str], cond: Cond) -> Entry {
    Entry::new(program, words, cond, Risk::R0)
}

/// Options that make the view of a command run on: it would not end by itself.
const FOLLOW: &[&str] = &["-f", "-F", "--follow"];

pub(super) const R0: &[Entry] = &[
    // Files and system state, plain.
    read("cat"),
    read("head"),
    read("wc"),
    read("ls"),
    read("stat"),
    read("file"),
    read("readlink"),
    read("realpath"),
    read("pwd"),
    read("id"),
    read("whoami"),
    read("uname"),
    read("uptime"),
    read("df"),
    read("du"),
    read("free"),
    read("lsblk"),
    read("lscpu"),
    read("lsmod"),
    read("lspci"),
    read("lsusb"),
    read("ps"),
    read("pstree"),
    read("printenv"),
    read("echo"),
    read("true"),
    read("false"),
    read("test"),
    read("["),
    read("cut"),
    read("tr"),
    read("grep"),
    read("egrep"),
    read("fgrep"),
    read("lsof"),
    read("hexdump"),
    read("strings"),
    read("netstat"),
    read("traceroute"),
    read("nslookup"),
    read("dig"),
    read("gpioinfo"),
    read("gpiodetect"),
    read("i2cdetect"),
    read("i2cget"),
    // Plain, with a way to write or to run on that is left out.
    when("tail", Cond::Lacks(FOLLOW)),
    when("sort", Cond::Lacks(&["-o", "--output"])),
    when("xxd", Cond::Lacks(&["-r"])),
    when("uniq", Cond::Fn(checks::uniq_reads)),
    when("date", Cond::Fn(checks::date_reads)),
    when("hostname", Cond::Fn(checks::hostname_reads)),
    when("printf", Cond::Fn(checks::printf_plain)),
    when("ss", Cond::Lacks(&["-K", "--kill"])),
    when(
        "sed",
        Cond::All(&[
            Cond::Lacks(&["-i", "--in-place", "-f", "--file", "-s", "--separate"]),
            Cond::Fn(checks::sed_reads),
        ]),
    ),
    when("awk", Cond::Fn(checks::awk_reads)),
    when(
        "find",
        Cond::Lacks(&[
            "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf",
            "-fls",
        ]),
    ),
    when(
        "dmesg",
        Cond::Lacks(&[
            "-c",
            "-C",
            "--clear",
            "-n",
            "--console-level",
            "-D",
            "--console-off",
            "-E",
            "--console-on",
            "-w",
            "--follow",
            "-W",
            "--follow-new",
        ]),
    ),
    when(
        "journalctl",
        Cond::Lacks(&[
            "--vacuum-size",
            "--vacuum-time",
            "--vacuum-files",
            "--rotate",
            "--flush",
            "--sync",
            "--follow",
            "-f",
            "--setup-keys",
            "--update-catalog",
        ]),
    ),
    // Network state.
    sub(
        "ip",
        &["addr"],
        Cond::Lacks(&["add", "del", "delete", "flush", "change", "replace"]),
    ),
    sub(
        "ip",
        &["address"],
        Cond::Lacks(&["add", "del", "delete", "flush", "change", "replace"]),
    ),
    sub(
        "ip",
        &["link"],
        Cond::Lacks(&["set", "add", "del", "delete", "change"]),
    ),
    sub(
        "ip",
        &["route"],
        Cond::Lacks(&[
            "add", "del", "delete", "change", "replace", "flush", "append", "prepend",
        ]),
    ),
    sub(
        "ip",
        &["neigh"],
        Cond::Lacks(&["add", "del", "delete", "change", "replace", "flush"]),
    ),
    sub(
        "ip",
        &["neighbor"],
        Cond::Lacks(&["add", "del", "delete", "change", "replace", "flush"]),
    ),
    when("ifconfig", Cond::Fn(checks::ifconfig_lists)),
    when(
        "route",
        Cond::Lacks(&["add", "del", "delete", "flush", "change"]),
    ),
    when("ping", Cond::Has(&["-c"])),
    when("ping6", Cond::Has(&["-c"])),
    // Services: only what looks.
    sub("systemctl", &["status"], Cond::Always),
    sub("systemctl", &["is-active"], Cond::Always),
    sub("systemctl", &["is-enabled"], Cond::Always),
    sub("systemctl", &["is-failed"], Cond::Always),
    sub("systemctl", &["list-units"], Cond::Always),
    sub("systemctl", &["list-unit-files"], Cond::Always),
    sub("systemctl", &["show"], Cond::Always),
    sub("systemctl", &["cat"], Cond::Always),
    // Samplers and board tools.
    when("top", Cond::HasAll(&["-b", "-n"])),
    when(
        "tegrastats",
        Cond::Lacks(&["--logfile", "--start", "--stop"]),
    ),
    when("candump", Cond::Has(&["-n", "-T"])),
    when(
        "nvpmodel",
        Cond::All(&[Cond::Has(&["-q"]), Cond::Lacks(&["-m"])]),
    ),
    when("jetson_clocks", Cond::Has(&["--show"])),
    when("v4l2-ctl", Cond::Fn(checks::v4l2_reads)),
];
