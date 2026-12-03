//! R2: high risk. Lasting changes, a cut link or a board that stops, an
//! actuator driven, or a reach beyond the board. Each use is confirmed alone.

use serux_types::risk::Risk;

use super::{always, checks, more_checks};
use crate::table::{Cond, Entry};

const fn high(program: &'static str) -> Entry {
    always(program, Risk::R2)
}

const fn when(program: &'static str, cond: Cond) -> Entry {
    Entry::new(program, &[], cond, Risk::R2)
}

const fn sub(program: &'static str, words: &'static [&'static str], cond: Cond) -> Entry {
    Entry::new(program, words, cond, Risk::R2)
}

const ROUTE_CHANGES: &[&str] = &[
    "add", "del", "delete", "change", "replace", "flush", "append", "prepend",
];

pub(super) const R2: &[Entry] = &[
    // The board stops or restarts.
    high("reboot"),
    high("shutdown"),
    high("poweroff"),
    high("halt"),
    high("telinit"),
    when("init", Cond::Sees(checks::init_stops)),
    sub("systemctl", &["reboot"], Cond::Always),
    sub("systemctl", &["poweroff"], Cond::Always),
    sub("systemctl", &["halt"], Cond::Always),
    sub("systemctl", &["kexec"], Cond::Always),
    sub("systemctl", &["suspend"], Cond::Always),
    sub("systemctl", &["hibernate"], Cond::Always),
    // Boot behaviour, and the services the link and the login depend on.
    sub("systemctl", &["enable"], Cond::Always),
    sub("systemctl", &["disable"], Cond::Always),
    sub("systemctl", &["mask"], Cond::Always),
    sub("systemctl", &["unmask"], Cond::Always),
    sub("systemctl", &["daemon-reload"], Cond::Always),
    sub(
        "systemctl",
        &["restart"],
        Cond::Sees(checks::touches_link_or_login),
    ),
    sub(
        "systemctl",
        &["stop"],
        Cond::Sees(checks::touches_link_or_login),
    ),
    // Storage and mounts.
    when("dd", Cond::Sees(checks::dd_writes)),
    high("mkfs"),
    high("mkswap"),
    high("wipefs"),
    high("fdisk"),
    high("sfdisk"),
    high("parted"),
    high("gdisk"),
    high("cryptsetup"),
    high("mount"),
    high("umount"),
    high("swapon"),
    high("swapoff"),
    high("flash_erase"),
    high("flashcp"),
    high("nandwrite"),
    high("ubiformat"),
    high("ubiattach"),
    // Removal and permissions at large.
    when("rm", Cond::Has(&["-r", "-R", "--recursive"])),
    high("rm"),
    high("shred"),
    high("truncate"),
    when("chmod", Cond::Has(&["-R", "--recursive"])),
    when("chown", Cond::Has(&["-R", "--recursive"])),
    high("cp"),
    high("mv"),
    when("ln", Cond::Sees(checks::touches_system_dir)),
    when("install", Cond::Sees(checks::touches_system_dir)),
    // Software.
    high("apt"),
    high("apt-get"),
    high("yum"),
    high("dnf"),
    high("opkg"),
    when(
        "dpkg",
        Cond::Has(&["-i", "--install", "-r", "--remove", "-P", "--purge"]),
    ),
    when(
        "rpm",
        Cond::Has(&["-i", "--install", "-e", "--erase", "-U", "--upgrade"]),
    ),
    sub("pip", &["install"], Cond::Always),
    sub("pip", &["uninstall"], Cond::Always),
    sub("pip3", &["install"], Cond::Always),
    sub("pip3", &["uninstall"], Cond::Always),
    sub("snap", &["install"], Cond::Always),
    sub("snap", &["remove"], Cond::Always),
    // Network: what can cut the link.
    sub("ip", &["route"], Cond::Has(ROUTE_CHANGES)),
    sub("ip", &["addr"], Cond::Has(&["flush"])),
    sub("ip", &["address"], Cond::Has(&["flush"])),
    sub("ip", &["link"], Cond::Has(&["down"])),
    high("nmcli"),
    high("wpa_cli"),
    high("netplan"),
    high("ifdown"),
    high("ifup"),
    high("iptables"),
    high("ip6tables"),
    high("nft"),
    high("ufw"),
    // Accounts and schedules.
    high("passwd"),
    high("chpasswd"),
    high("usermod"),
    high("useradd"),
    high("userdel"),
    high("visudo"),
    when("crontab", Cond::Sees(checks::crontab_edits)),
    // Peripherals, actuators and performance.
    high("gpioset"),
    high("i2cset"),
    high("i2ctransfer"),
    high("spidev_test"),
    high("cansend"),
    high("cangen"),
    high("isotpsend"),
    when("v4l2-ctl", Cond::Sees(checks::v4l2_sets)),
    when("nvpmodel", Cond::Has(&["-m"])),
    high("cpufreq-set"),
    high("jetson_clocks"),
    // A reach beyond the board.
    when(
        "curl",
        Cond::Has(&["-o", "-O", "--output", "--remote-name"]),
    ),
    high("wget"),
    high("scp"),
    high("sftp"),
    high("rsync"),
    high("ftp"),
    high("tftp"),
    high("nc"),
    high("ncat"),
    high("socat"),
    high("telnet"),
    high("ssh"),
    // The journal: what rotates or is vacuumed is gone.
    when(
        "journalctl",
        Cond::Has(&[
            "--vacuum-size",
            "--vacuum-time",
            "--vacuum-files",
            "--rotate",
            "--flush",
            "--sync",
        ]),
    ),
    // The ones that hold the system up.
    when("kill", Cond::Sees(checks::kills_the_system)),
    when("pkill", Cond::Sees(checks::kills_the_system)),
    when("killall", Cond::Sees(checks::kills_the_system)),
    when("sysctl", Cond::Sees(checks::sysctl_sets_kernel)),
    // From the reference list of Linux commands (T122).
    when("tee", Cond::Sees(more_checks::tee_writes_system)),
    high("efibootmgr"),
    high("ethtool"),
    high("sgdisk"),
    sub("udisksctl", &["mount"], Cond::Always),
    sub("udisksctl", &["unmount"], Cond::Always),
    sub("udisksctl", &["power-off"], Cond::Always),
    sub("udisksctl", &["loop-setup"], Cond::Always),
    sub("udisksctl", &["loop-delete"], Cond::Always),
    sub("udisksctl", &["unlock"], Cond::Always),
    sub("udisksctl", &["lock"], Cond::Always),
    sub("rfkill", &["block"], Cond::Always),
    sub("iw", &["dev"], Cond::Sees(more_checks::iw_dev_changes)),
    sub("iw", &["reg", "set"], Cond::Always),
    high("tar"),
    high("update-initramfs"),
    high("resize2fs"),
    high("dhclient"),
    high("dhcpcd"),
    high("wpa_supplicant"),
    high("slcand"),
    high("canplayer"),
];
