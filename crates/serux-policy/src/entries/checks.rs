//! Conditions of table entries that the plain ones (`Lacks`, `Has`) cannot say.
//! Each sees the literal arguments after the program and its words.

fn positional<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect()
}

/// `date` with no argument, or only `+format`: it reads the clock. Anything else may set it.
pub(super) fn date_reads(args: &[&str]) -> bool {
    args.iter().all(|a| a.starts_with('+'))
}

/// `hostname` with no name given: it prints. With a name it sets it.
pub(super) fn hostname_reads(args: &[&str]) -> bool {
    positional(args).is_empty()
}

/// `uniq [options] [input]`: a second file argument is the output file.
pub(super) fn uniq_reads(args: &[&str]) -> bool {
    positional(args).len() <= 1
}

/// `printf` with a `%n` in its format writes through a pointer.
pub(super) fn printf_plain(args: &[&str]) -> bool {
    args.first().is_none_or(|format| !format.contains("%n"))
}

/// `ifconfig` alone or with an interface name or `-a` only: it lists.
pub(super) fn ifconfig_lists(args: &[&str]) -> bool {
    args.len() <= 1 && !args.iter().any(|a| matches!(*a, "up" | "down"))
}

/// `awk` whose program writes nowhere and runs nothing. A program text with `>`,
/// `|`, `system`, `getline` or `ENVIRON` is not read further; the text is judged
/// as a whole, so a harmless comparison with `>` also stops here and is asked.
pub(super) fn awk_reads(args: &[&str]) -> bool {
    const BAD: [&str; 6] = [">", "|", "system", "getline", "ENVIRON", "close"];
    !args
        .iter()
        .any(|a| !a.starts_with('-') && BAD.iter().any(|b| a.contains(b)))
}

/// `sed` with a script that only prints, deletes or substitutes. The script is
/// the first argument that is not an option; one that is not plainly one of
/// those (a `w` or `e` command or flag could write a file or run a program) is
/// not read as safe.
pub(super) fn sed_reads(args: &[&str]) -> bool {
    positional(args)
        .first()
        .is_some_and(|script| sed_script_safe(script))
}

fn sed_script_safe(script: &str) -> bool {
    let rest =
        script.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, ',' | '$' | ' '));
    let mut chars = rest.chars();
    match chars.next() {
        Some('p' | 'P' | 'd' | 'q' | '=') => chars.as_str().is_empty(),
        Some('s') => match chars.next() {
            Some(delim) if !delim.is_alphanumeric() && delim != '\\' => {
                let parts: Vec<&str> = chars.as_str().split(delim).collect();
                parts.len() == 3
                    && parts[2]
                        .chars()
                        .all(|f| matches!(f, 'g' | 'G' | 'i' | 'I' | 'p' | '0'..='9'))
            }
            _ => false,
        },
        _ => false,
    }
}

/// `v4l2-ctl` that lists or reads: nothing sets a control, a format or a parameter.
pub(super) fn v4l2_reads(args: &[&str]) -> bool {
    let lists = args
        .iter()
        .any(|a| matches!(*a, "--list-devices" | "--all"));
    let sets = args
        .iter()
        .any(|a| a.starts_with("--set") || *a == "-c" || a.starts_with("--stream"));
    lists && !sets
}

/// `v4l2-ctl` that changes a setting or streams.
pub(super) fn v4l2_sets(args: &[&str]) -> bool {
    args.iter()
        .any(|a| a.starts_with("--set") || *a == "-c" || a.starts_with("--stream"))
}

/// A service whose restart or stop can cut the link or the login.
pub(super) fn touches_link_or_login(args: &[&str]) -> bool {
    positional(args).iter().any(|a| {
        let name = a.strip_suffix(".service").unwrap_or(a);
        matches!(
            name,
            "networking" | "NetworkManager" | "systemd-networkd" | "sshd" | "ssh"
        ) || name.starts_with("getty@")
            || name.starts_with("serial-getty@")
    })
}

/// A target of `kill`, `pkill` or `killall` that holds the system up: process 1,
/// every process (`-1`), `sshd`, `systemd*`, `init`.
pub(super) fn kills_the_system(args: &[&str]) -> bool {
    args.iter()
        .any(|a| matches!(*a, "1" | "-1" | "sshd" | "init") || a.starts_with("systemd"))
}

/// `init 0` and `init 6` stop or restart the board.
pub(super) fn init_stops(args: &[&str]) -> bool {
    matches!(args.first(), Some(&"0" | &"6"))
}

/// The key of every `name=value` in a `sysctl` command.
fn sysctl_keys<'a>(args: &[&'a str]) -> Vec<&'a str> {
    args.iter()
        .filter(|a| !a.starts_with('-'))
        .filter_map(|a| a.split_once('=').map(|(k, _)| k))
        .collect()
}

/// `sysctl` setting a key that changes the kernel's own behaviour, or the
/// forwarding and routing of an interface.
pub(super) fn sysctl_sets_kernel(args: &[&str]) -> bool {
    sysctl_keys(args).iter().any(|k| {
        k.starts_with("kernel.")
            || k.starts_with("net.ipv4.conf.")
            || k.starts_with("net.ipv6.conf.")
    })
}

/// `sysctl` setting only `vm.` and `net.` keys.
pub(super) fn sysctl_sets_vm_or_net(args: &[&str]) -> bool {
    let keys = sysctl_keys(args);
    !keys.is_empty()
        && keys
            .iter()
            .all(|k| k.starts_with("vm.") || k.starts_with("net."))
}

/// `dd` with an output file.
pub(super) fn dd_writes(args: &[&str]) -> bool {
    args.iter().any(|a| a.starts_with("of="))
}

/// Some path argument is inside a system directory. For `ln` and `install` the
/// target is the last argument, but any path there is enough to ask.
pub(super) fn touches_system_dir(args: &[&str]) -> bool {
    const SYSTEM_DIRS: [&str; 6] = ["/etc", "/boot", "/lib", "/usr", "/bin", "/sbin"];
    positional(args)
        .iter()
        .any(|p| SYSTEM_DIRS.iter().any(|d| crate::table::is_under(p, d)))
}

/// `dd` writing to the boot medium.
pub(super) fn dd_to_boot_medium(args: &[&str]) -> bool {
    args.iter()
        .filter_map(|a| a.strip_prefix("of="))
        .any(crate::paths::is_boot_medium)
}

/// `dd` writing to a fuse, OTP or NVMEM node.
pub(super) fn dd_to_fuse(args: &[&str]) -> bool {
    args.iter()
        .filter_map(|a| a.strip_prefix("of="))
        .any(crate::paths::is_fuse_node)
}

/// `rm` told to remove the root, or not to protect it.
pub(super) fn rm_root(args: &[&str]) -> bool {
    args.iter()
        .any(|a| matches!(*a, "/" | "/*") || *a == "--no-preserve-root")
}

/// A `mkfs` on the whole of the boot medium.
pub(super) fn mkfs_whole_medium(args: &[&str]) -> bool {
    positional(args)
        .iter()
        .any(|a| crate::paths::is_boot_medium(a))
}

/// `flash_erase` on `/dev/mtd0`, which holds the boot loader.
pub(super) fn flash_erase_boot(args: &[&str]) -> bool {
    positional(args).contains(&"/dev/mtd0")
}

/// `crontab -l` only lists; the others change the table.
pub(super) fn crontab_edits(args: &[&str]) -> bool {
    !args.contains(&"-l")
}
