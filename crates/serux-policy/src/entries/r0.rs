//! R0: reads. Nothing that lasts, and not the running state, changes.

use serux_types::risk::Risk;

use super::{always, checks, more_checks};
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
    // From the reference list of Linux commands (T122, DESIGN.md 4.8.6).
    read("lshw"),
    read("last"),
    read("lastb"),
    read("lastlog"),
    read("pidof"),
    read("pgrep"),
    read("diff"),
    read("readelf"),
    read("objdump"),
    read("lsinitramfs"),
    read("sync"),
    when("ldconfig", Cond::Fn(more_checks::ldconfig_prints)),
    when("fuser", Cond::Fn(more_checks::fuser_lists)),
    when("vnstat", Cond::Fn(more_checks::vnstat_reads)),
    when("systemd-analyze", Cond::Fn(more_checks::analyze_reads)),
    sub("udevadm", &["info"], Cond::Always),
    sub("udevadm", &["test"], Cond::Always),
    sub("udevadm", &["test-builtin"], Cond::Always),
    sub("udevadm", &["verify"], Cond::Always),
    sub("udevadm", &["settle"], Cond::Always),
    when("efibootmgr", Cond::Fn(more_checks::efibootmgr_lists)),
    when("ethtool", Cond::Fn(more_checks::ethtool_reads)),
    // Only the listing forms: an R2 entry for each program stays the answer for the writes
    // (DESIGN.md 4.8.6), so `nft list ruleset` is read from the device and `nft add rule` is not.
    when("nft", Cond::Fn(more_checks::nft_reads)),
    when("iptables", Cond::Fn(more_checks::iptables_reads)),
    when("ip6tables", Cond::Fn(more_checks::iptables_reads)),
    sub("iw", &["dev"], Cond::Fn(more_checks::iw_dev_reads)),
    sub("iw", &["reg", "get"], Cond::Always),
    when("rfkill", Cond::Fn(more_checks::rfkill_lists)),
    when("amixer", Cond::Fn(more_checks::amixer_reads)),
    when("pactl", Cond::Fn(more_checks::pactl_reads)),
    when("aplay", Cond::Fn(more_checks::audio_lists)),
    when("arecord", Cond::Fn(more_checks::audio_lists)),
    sub("wpctl", &["status"], Cond::Always),
    sub("wpctl", &["inspect"], Cond::Always),
    sub("wpctl", &["get-volume"], Cond::Always),
    when("mtr", Cond::Fn(more_checks::mtr_report)),
    when("curl", Cond::Fn(more_checks::curl_local_get)),
    when("tar", Cond::Fn(more_checks::tar_lists)),
    when("taskset", Cond::Fn(more_checks::taskset_shows)),
    when("chrt", Cond::Fn(more_checks::chrt_shows)),
    when("sysctl", Cond::Fn(more_checks::sysctl_reads)),
    when("dpkg", Cond::Fn(more_checks::dpkg_queries)),
    when("rpm", Cond::Fn(more_checks::rpm_queries)),
    sub("pip", &["list"], Cond::Always),
    sub("pip3", &["list"], Cond::Always),
    sub("snap", &["list"], Cond::Always),
    when("crontab", Cond::Has(&["-l"])),
    when("mount", Cond::Fn(more_checks::mount_lists)),
    when("fdisk", Cond::Fn(more_checks::disk_lists)),
    when("parted", Cond::Fn(more_checks::parted_reads)),
    when("sgdisk", Cond::Fn(more_checks::sgdisk_reads)),
    when("tee", Cond::Fn(more_checks::tee_writes_nothing)),
    sub("systemctl", &["list-timers"], Cond::Always),
    sub("systemctl", &["list-sockets"], Cond::Always),
    sub("systemctl", &["list-dependencies"], Cond::Always),
    sub("systemctl", &["get-default"], Cond::Always),
    sub("systemctl", &["is-system-running"], Cond::Always),
    // DESIGN.md 4.9.17 (a): the read-only spellings, options before the subcommand included.
    when("nmcli", Cond::Fn(more_checks::nmcli_reads)),
    when("wpa_cli", Cond::Fn(more_checks::wpa_cli_reads)),
    read("nl"),
    when("command", Cond::Fn(more_checks::command_looks_up)),
    sub("udisksctl", &["status"], Cond::Always),
    sub("udisksctl", &["info"], Cond::Always),
    sub("udisksctl", &["dump"], Cond::Always),
];
