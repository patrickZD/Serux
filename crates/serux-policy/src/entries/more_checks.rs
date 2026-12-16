//! Conditions for the commands of the network, audio, disk and package tools.
//! Each sees the literal arguments after the program and the words the entry names.

fn positional<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect()
}

fn flags<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter()
        .copied()
        .filter(|a| a.starts_with('-'))
        .collect()
}

/// The first word that is not an option, skipping options that take a value.
fn verb<'a>(args: &[&'a str], with_value: &[&str]) -> Option<&'a str> {
    let mut i = 0;
    while let Some(arg) = args.get(i).copied() {
        if with_value.contains(&arg) {
            i += 2;
        } else if arg.starts_with('-') {
            i += 1;
        } else {
            return Some(arg);
        }
    }
    None
}

// --- ethtool ------------------------------------------------------------------

/// Only options that show: the driver, statistics, features, pause, coalesce, ring, address.
pub(super) fn ethtool_reads(args: &[&str]) -> bool {
    const SHOW: [&str; 18] = [
        "-i",
        "--driver",
        "-S",
        "--statistics",
        "-k",
        "--show-features",
        "-a",
        "--show-pause",
        "-c",
        "--show-coalesce",
        "-g",
        "--show-ring",
        "-P",
        "--show-permanent-addr",
        "-m",
        "--dump-module-eeprom",
        "-T",
        "--show-time-stamping",
    ];
    flags(args).iter().all(|f| SHOW.contains(f))
}

// --- efibootmgr -----------------------------------------------------------------

/// `efibootmgr` alone or with `-v`: it lists the boot entries.
pub(super) fn efibootmgr_lists(args: &[&str]) -> bool {
    args.iter().all(|a| matches!(*a, "-v" | "--verbose"))
}

// --- audio ----------------------------------------------------------------------

const AMIXER_VALUE_OPTIONS: [&str; 2] = ["-c", "-D"];

/// `amixer` that only reads: no verb, or one of the read verbs.
pub(super) fn amixer_reads(args: &[&str]) -> bool {
    match verb(args, &AMIXER_VALUE_OPTIONS) {
        None => true,
        Some(v) => matches!(
            v,
            "get" | "sget" | "controls" | "scontrols" | "contents" | "scontents"
        ),
    }
}

/// `amixer` that sets a control: volume, mute, switches.
pub(super) fn amixer_sets(args: &[&str]) -> bool {
    matches!(
        verb(args, &AMIXER_VALUE_OPTIONS),
        Some("set" | "sset" | "cset")
    )
}

/// `pactl` that lists or reads.
pub(super) fn pactl_reads(args: &[&str]) -> bool {
    matches!(verb(args, &["-s", "--server"]), Some(v) if matches!(v, "info" | "stat" | "list") || v.starts_with("get-"))
}

/// `pactl` that changes a volume, a mute, a default or where a stream goes.
pub(super) fn pactl_sets(args: &[&str]) -> bool {
    matches!(verb(args, &["-s", "--server"]), Some(v) if v.starts_with("set-") || v.starts_with("suspend-") || v.starts_with("move-"))
}

/// `aplay` or `arecord` listing devices.
pub(super) fn audio_lists(args: &[&str]) -> bool {
    args.iter()
        .any(|a| matches!(*a, "-l" | "-L" | "--list-devices" | "--list-pcms"))
}

/// `speaker-test` with a bound on its length: it ends by itself.
pub(super) fn speaker_test_bounded(args: &[&str]) -> bool {
    args.contains(&"-l") || args.contains(&"--nloops")
}

// --- radios ---------------------------------------------------------------------

/// `rfkill` alone, or `list`: the state of the radios.
pub(super) fn rfkill_lists(args: &[&str]) -> bool {
    match positional(args).first() {
        None => true,
        Some(first) => *first == "list",
    }
}

/// Words of `iw` that change the radio or the connection.
const IW_CHANGES: [&str; 14] = [
    "set",
    "connect",
    "disconnect",
    "del",
    "add",
    "ibss",
    "mesh",
    "scan",
    "offchannel",
    "cac",
    "roc",
    "cqm",
    "ap",
    "authenticate",
];

/// `iw dev` reading: info, link, station and survey.
pub(super) fn iw_dev_reads(args: &[&str]) -> bool {
    !args.iter().any(|a| IW_CHANGES.contains(a))
}

/// `iw dev` changing it, except a scan (which is asked about as unclear).
pub(super) fn iw_dev_changes(args: &[&str]) -> bool {
    args.iter().any(|a| IW_CHANGES.contains(a) && *a != "scan")
}

// --- system state ---------------------------------------------------------------

/// `mount` with no argument lists the mounts; with one it mounts.
pub(super) fn mount_lists(args: &[&str]) -> bool {
    args.is_empty()
}

/// `fdisk -l` and `parted -l` list every disk and change nothing.
pub(super) fn disk_lists(args: &[&str]) -> bool {
    args.iter().any(|a| matches!(*a, "-l" | "--list")) && positional(args).len() <= 1
}

/// `parted <disk> print`, and `parted -l`.
pub(super) fn parted_reads(args: &[&str]) -> bool {
    const WRITES: [&str; 11] = [
        "mklabel",
        "mktable",
        "mkpart",
        "rm",
        "resizepart",
        "name",
        "set",
        "toggle",
        "unit",
        "rescue",
        "align-check",
    ];
    let words = positional(args);
    let prints = words.iter().any(|w| matches!(*w, "print" | "p"));
    (prints || args.contains(&"-l") || args.contains(&"--list"))
        && !words.iter().any(|w| WRITES.contains(w))
}

/// `sgdisk` that prints, shows or verifies and writes nothing.
pub(super) fn sgdisk_reads(args: &[&str]) -> bool {
    let f = flags(args);
    !f.is_empty()
        && f.iter()
            .all(|a| matches!(*a, "-p" | "--print" | "-i" | "--info" | "-v" | "--verify"))
}

/// `sysctl` reading: no `name=value` and none of the options that write or load.
pub(super) fn sysctl_reads(args: &[&str]) -> bool {
    !args
        .iter()
        .any(|a| a.contains('=') || matches!(*a, "-w" | "--write" | "-p" | "--load" | "--system"))
}

/// `ldconfig -p` prints the cache; anything else rebuilds it.
pub(super) fn ldconfig_prints(args: &[&str]) -> bool {
    args.iter().any(|a| matches!(*a, "-p" | "--print-cache"))
}

/// `dpkg` querying, not installing or removing.
pub(super) fn dpkg_queries(args: &[&str]) -> bool {
    const QUERY: [&str; 12] = [
        "-l",
        "--list",
        "-L",
        "--listfiles",
        "-s",
        "--status",
        "-S",
        "--search",
        "-p",
        "--print-avail",
        "--get-selections",
        "--print-architecture",
    ];
    let f = flags(args);
    !f.is_empty() && f.iter().all(|a| QUERY.contains(a))
}

/// `rpm -q...`: queries only.
pub(super) fn rpm_queries(args: &[&str]) -> bool {
    let f = flags(args);
    !f.is_empty()
        && f.iter().all(|a| {
            a.starts_with('-')
                && !a.starts_with("--")
                && a[1..].chars().all(|c| "qalfispd".contains(c))
        })
        && f.iter().any(|a| a.contains('q'))
}

// --- `tar`, `curl`, `iperf3`, `tcpdump` -----------------------------------------

/// `tar` listing an archive and doing nothing else.
pub(super) fn tar_lists(args: &[&str]) -> bool {
    const OTHER: [&str; 13] = [
        "-x",
        "-c",
        "-r",
        "-u",
        "-A",
        "--extract",
        "--get",
        "--create",
        "--append",
        "--update",
        "--delete",
        "--concatenate",
        "--diff",
    ];
    let listing = args.iter().any(|a| {
        *a == "--list" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('t'))
    });
    listing
        && !args
            .iter()
            .any(|a| OTHER.iter().any(|o| super::super::table::present(&[a], o)))
}

fn loopback_url(arg: &str) -> bool {
    let rest = arg.split_once("://").map_or(arg, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    let name = host
        .strip_prefix('[')
        .and_then(|h| h.split(']').next())
        .unwrap_or_else(|| host.split(':').next().unwrap_or(host));
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

/// `curl` that fetches from this board's own address and sends nothing but a request.
pub(super) fn curl_local_get(args: &[&str]) -> bool {
    const SENDS: [&str; 17] = [
        "-X",
        "--request",
        "-d",
        "--data",
        "--data-binary",
        "--data-raw",
        "--data-urlencode",
        "-T",
        "--upload-file",
        "-F",
        "--form",
        "-K",
        "--config",
        "-o",
        "--output",
        "-O",
        "--remote-name",
    ];
    let urls: Vec<&&str> = args
        .iter()
        .filter(|a| a.contains("://") || a.starts_with("localhost"))
        .collect();
    !urls.is_empty()
        && urls.iter().all(|u| loopback_url(u))
        && !args
            .iter()
            .any(|a| SENDS.iter().any(|s| super::super::table::present(&[a], s)))
}

/// `tcpdump` that ends after a number of packets and writes nothing.
pub(super) fn tcpdump_counted(args: &[&str]) -> bool {
    args.contains(&"-c")
        && !args
            .iter()
            .any(|a| matches!(*a, "-w" | "-z" | "-W" | "-C" | "-G" | "-r"))
}

/// `mtr` as a report of a number of cycles; without that it is a screen that runs on.
pub(super) fn mtr_report(args: &[&str]) -> bool {
    args.iter()
        .any(|a| matches!(*a, "-r" | "--report" | "-w" | "--report-wide"))
        && args.iter().any(|a| matches!(*a, "-c" | "--report-cycles"))
}

// --- scheduling -----------------------------------------------------------------

/// `taskset -p <pid>`: shows the affinity of a process. A mask after the pid sets it.
pub(super) fn taskset_shows(args: &[&str]) -> bool {
    args.iter()
        .any(|a| a.starts_with('-') && !a.starts_with("--") && a[1..].contains('p'))
        && positional(args).len() == 1
}

/// `taskset -p <mask> <pid>`: sets the affinity of a running process.
pub(super) fn taskset_sets(args: &[&str]) -> bool {
    args.iter()
        .any(|a| a.starts_with('-') && !a.starts_with("--") && a[1..].contains('p'))
        && positional(args).len() >= 2
}

/// `chrt -p <pid>` and `chrt -m`: show a policy.
pub(super) fn chrt_shows(args: &[&str]) -> bool {
    const POLICY: [&str; 8] = ["-f", "-r", "-o", "-b", "-i", "-d", "--fifo", "--rr"];
    let has = |p: &[&str]| args.iter().any(|a| p.contains(a));
    (has(&["-m", "--max"]) && positional(args).is_empty())
        || (has(&["-p", "--pid"]) && positional(args).len() == 1 && !has(&POLICY))
}

/// `chrt` setting a real-time policy on a process: it can starve everything else.
pub(super) fn chrt_sets(args: &[&str]) -> bool {
    args.iter().any(|a| {
        matches!(
            *a,
            "-f" | "-r"
                | "-o"
                | "-b"
                | "-i"
                | "-d"
                | "--fifo"
                | "--rr"
                | "--other"
                | "--batch"
                | "--idle"
        )
    }) && args.iter().any(|a| matches!(*a, "-p" | "--pid"))
}

/// `iperf3` as a client: it sends traffic for a while and ends.
pub(super) fn iperf_client(args: &[&str]) -> bool {
    args.iter().any(|a| matches!(*a, "-c" | "--client"))
        && !args
            .iter()
            .any(|a| matches!(*a, "-s" | "--server" | "-D" | "--daemon"))
}

/// `vnstat` reading its database; the options that add, remove or rename an interface are left out.
pub(super) fn vnstat_reads(args: &[&str]) -> bool {
    !args.iter().any(|a| {
        matches!(
            *a,
            "--add"
                | "--remove"
                | "--delete"
                | "--rename"
                | "--update"
                | "-u"
                | "--create"
                | "--cleartop"
        )
    })
}

/// `systemd-analyze` with no verb, or a verb that only reports.
pub(super) fn analyze_reads(args: &[&str]) -> bool {
    const READS: [&str; 9] = [
        "time",
        "blame",
        "critical-chain",
        "plot",
        "dot",
        "unit-paths",
        "security",
        "calendar",
        "timespan",
    ];
    positional(args).first().is_none_or(|v| READS.contains(v))
}

/// `fuser` that lists the processes using a file and does not kill them.
pub(super) fn fuser_lists(args: &[&str]) -> bool {
    !args.iter().any(|a| {
        *a == "--kill" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('k'))
    })
}

/// `sgdisk` that wipes or rewrites the partition table of the boot medium.
pub(super) fn sgdisk_wipes_boot_medium(args: &[&str]) -> bool {
    let wipes = args.iter().any(|a| {
        matches!(
            *a,
            "-Z" | "--zap-all"
                | "-z"
                | "--zap"
                | "-o"
                | "--clear"
                | "-g"
                | "--mbrtogpt"
                | "-m"
                | "--gpttombr"
        )
    });
    wipes
        && positional(args)
            .iter()
            .any(|p| crate::paths::is_boot_medium(p))
}

/// The worst risk of the files `tee` writes: none is R0, `/dev/null` is R0.
fn tee_risk(args: &[&str]) -> serux_types::risk::Risk {
    positional(args)
        .iter()
        .map(|p| crate::paths::write_risk(&crate::command::Word::literal(p)))
        .max()
        .unwrap_or(serux_types::risk::Risk::R0)
}

pub(super) fn tee_writes_forbidden(args: &[&str]) -> bool {
    tee_risk(args) == serux_types::risk::Risk::R3
}

pub(super) fn tee_writes_system(args: &[&str]) -> bool {
    tee_risk(args) == serux_types::risk::Risk::R2
}

pub(super) fn tee_writes_files(args: &[&str]) -> bool {
    tee_risk(args) == serux_types::risk::Risk::R1
}

pub(super) fn tee_writes_nothing(args: &[&str]) -> bool {
    tee_risk(args) == serux_types::risk::Risk::R0
}

/// Drops the leading options of `nmcli`, giving the words that name what it does. `None`
/// when an option is not one of the display options: `-s` shows secrets, so it is not here.
fn nmcli_words<'a>(args: &[&'a str]) -> Option<Vec<&'a str>> {
    let mut words = Vec::new();
    let mut iter = args.iter().copied();
    while let Some(arg) = iter.next() {
        if !arg.starts_with('-') {
            words.push(arg);
            words.extend(iter);
            break;
        }
        match arg {
            "-t" | "--terse" | "-p" | "--pretty" | "-e" | "--escape" => {}
            "-f" | "--fields" | "-m" | "--mode" | "-c" | "--colors" | "-w" | "--wait" => {
                iter.next()?;
            }
            _ if arg.starts_with("--fields=")
                || arg.starts_with("--mode=")
                || arg.starts_with("--colors=")
                || arg.starts_with("--wait=") => {}
            _ => return None,
        }
    }
    Some(words)
}

/// `nmcli` showing state: general, device, device show/wifi list, connection show, radio.
/// nmcli accepts unique abbreviations (`dev` for `device`, `con` for `connection`),
/// so each branch accepts the shortest unambiguous prefix.
pub(super) fn nmcli_reads(args: &[&str]) -> bool {
    let Some(words) = nmcli_words(args) else {
        return false;
    };
    let w: Vec<&str> = words.to_vec();
    match w.as_slice() {
        [] => true,
        [cmd, rest @ ..] if is_nmcli("general", cmd) => matches!(rest, [] | ["status"]),
        [cmd] if is_nmcli("radio", cmd) => true,
        [cmd, sub] if is_nmcli("radio", cmd) => is_nmcli("wifi", sub),
        [cmd] if is_nmcli("device", cmd) => true,
        [cmd, sub] if is_nmcli("device", cmd) && is_nmcli("status", sub) => true,
        [cmd, sub] if is_nmcli("device", cmd) && is_nmcli("show", sub) => true,
        [cmd, sub, _] if is_nmcli("device", cmd) && is_nmcli("show", sub) => true,
        [cmd, sub] if is_nmcli("device", cmd) && is_nmcli("wifi", sub) => true,
        [cmd, sub, act, ..]
            if is_nmcli("device", cmd) && is_nmcli("wifi", sub) && is_nmcli("list", act) =>
        {
            true
        }
        [cmd] if is_nmcli("connection", cmd) => true,
        [cmd, sub] if is_nmcli("connection", cmd) && is_nmcli("show", sub) => true,
        [cmd, sub, name]
            if is_nmcli("connection", cmd) && is_nmcli("show", sub) && !name.starts_with('-') =>
        {
            true
        }
        _ => false,
    }
}

/// True when `input` is a prefix of `full` with at least 3 characters,
/// or equals `full` exactly. nmcli needs unique prefixes; for the words
/// we care about, 3 characters is always unambiguous.
fn is_nmcli(full: &str, input: &str) -> bool {
    let input_lower = input.to_ascii_lowercase();
    input_lower.len() >= 3 && full.starts_with(&input_lower) || input_lower == full
}

/// `wpa_cli` asking: status, list_networks, scan_results, signal_poll, with or without `-i <if>`.
pub(super) fn wpa_cli_reads(args: &[&str]) -> bool {
    let mut rest = args;
    if let ["-i", _, tail @ ..] = rest {
        rest = tail;
    } else if let [first, tail @ ..] = rest {
        if first.starts_with("-i") && first.len() > 2 {
            rest = tail;
        }
    }
    matches!(
        rest,
        ["status"] | ["status", "verbose"] | ["list_networks"] | ["scan_results"] | ["signal_poll"]
    )
}

/// `command -v name` and `command -V name` look a name up; `command name` would run it.
pub(super) fn command_looks_up(args: &[&str]) -> bool {
    matches!(args, ["-v" | "-V", first, ..] if !first.starts_with('-'))
}

// --- firewall listing -----------------------------------------------------------

/// `nft` only listing: `list`, `describe`, `monitor` and `export`.
/// Everything else (add, delete, replace, insert, flush, rename, reset, destroy, create,
/// import) is a write, left at R2. `-f` reads a script and runs it, `-i` runs commands
/// typed in, so either of those keeps the command at R2 whatever the verb says.
pub(super) fn nft_reads(args: &[&str]) -> bool {
    // Asking for the version prints it and does nothing else, as long as it stands alone.
    if matches!(args, ["-v" | "--version"]) {
        return true;
    }
    if args
        .iter()
        .any(|a| matches!(*a, "-f" | "--file" | "-i" | "--interactive"))
    {
        return false;
    }
    let pos = positional(args);
    matches!(
        pos.first(),
        Some(&"list" | &"describe" | &"monitor" | &"export")
    )
}

/// `iptables` / `ip6tables` only listing: `-L`, `--list`, `-S`, `--list-rules`,
/// `-C`, `--check`, `-n` alone (with no action it lists), and `-Z` with `-L`.
/// Any flag not in this set may change rules (e.g. `-F`, `-A`, `-D`, `-I`, `-X`),
/// so the whole command stays R2.
const IPTABLES_READ_FLAGS: &[&str] = &[
    "-L",
    "--list",
    "-S",
    "--list-rules",
    "-C",
    "--check",
    "-n",
    "--numeric",
    "-v",
    "--verbose",
    "--line-numbers",
    "-t",
    "--table",
    "-Z",
    "--zero",
    "-w",
    "--wait",
    "-W",
    "--wait-interval",
];

pub(super) fn iptables_reads(args: &[&str]) -> bool {
    // `-V` / `--version` prints the version and exits before any other flag is looked at.
    if matches!(args, ["-V" | "--version"]) {
        return true;
    }
    if args.is_empty() {
        // Bare `iptables` prints usage, harmless.
        return true;
    }
    // `-C` asks whether a rule is there; everything after it only describes that rule, so no
    // other flag of the line can change anything.
    if args.iter().any(|a| matches!(*a, "-C" | "--check")) {
        return true;
    }
    // Otherwise every flag must be in the allow-list, and one must be a listing flag.
    let has_listing = args
        .iter()
        .any(|a| matches!(*a, "-L" | "--list" | "-S" | "--list-rules"));
    if !has_listing {
        return false;
    }
    args.iter()
        .filter(|a| a.starts_with('-'))
        .all(|a| IPTABLES_READ_FLAGS.contains(a))
}
