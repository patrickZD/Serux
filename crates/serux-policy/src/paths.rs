//! The risk of a file a command writes to with `>`, `>>`, `&>` and the like
//! (DESIGN.md 4.8.6, "重定向目标规则"), and the device nodes named in R3.

use serux_types::risk::Risk;

use crate::command::Word;

/// Directories where a write is a change to the system, not to a scratch file.
const SYSTEM_PREFIXES: [&str; 5] = ["/dev/", "/sys/", "/proc/sys/", "/boot/", "/etc/"];

/// `path` with repeated slashes and `.` folded away. `None` when it holds `..`:
/// where that leads is not worked out here, so the path is not trusted.
pub(crate) fn normalize(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            other => parts.push(other),
        }
    }
    let joined = parts.join("/");
    Some(if path.starts_with('/') {
        format!("/{joined}")
    } else {
        joined
    })
}

/// The whole-disk nodes of the boot medium. A partition is not one of these.
pub(crate) fn is_boot_medium(path: &str) -> bool {
    let Some(path) = normalize(path) else {
        return false;
    };
    let whole = |prefix: &str| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && !rest.contains('p'))
    };
    whole("/dev/mmcblk")
        || whole("/dev/nvme")
        || path.strip_prefix("/dev/sd").is_some_and(|r| r.len() == 1)
        || path.strip_prefix("/dev/mtd").is_some_and(|r| !r.is_empty())
}

/// Nodes that write a fuse, an OTP cell or an nvmem cell: burned once, for good.
pub(crate) fn is_fuse_node(path: &str) -> bool {
    let Some(path) = normalize(path) else {
        return false;
    };
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        ["sys", "devices", rest @ ..] => rest.iter().any(|p| p.starts_with("fuse")),
        ["sys", "firmware", rest @ ..] => rest.iter().any(|p| p.starts_with("otp")),
        ["sys", "bus", "nvmem", "devices", _, "nvmem"] => true,
        _ => false,
    }
}

/// The risk of writing to `target`.
pub(crate) fn write_risk(target: &Word) -> Risk {
    if target.dynamic || target.text.contains(['$', '`']) {
        return Risk::U;
    }
    let Some(path) = normalize(&target.text) else {
        return Risk::U;
    };
    if path == "/dev/null" {
        return Risk::R0;
    }
    if is_boot_medium(&path) || is_fuse_node(&path) {
        return Risk::R3;
    }
    let with_slash = format!("{path}/");
    if SYSTEM_PREFIXES.iter().any(|p| with_slash.starts_with(p)) {
        return Risk::R2;
    }
    Risk::R1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str) -> Word {
        Word::literal(text)
    }

    #[test]
    fn paths_are_folded_and_a_parent_reference_is_not_trusted() {
        assert_eq!(normalize("/a//b/./c").as_deref(), Some("/a/b/c"));
        assert_eq!(normalize("a/b").as_deref(), Some("a/b"));
        assert_eq!(normalize("/tmp/../etc/x"), None);
        assert_eq!(normalize("../x"), None);
    }

    #[test]
    fn the_boot_medium_is_the_disk_and_not_a_partition() {
        for (path, yes) in [
            ("/dev/mmcblk0", true),
            ("/dev/mmcblk0p1", false),
            ("/dev/nvme0n1", true),
            ("/dev/nvme0n1p2", false),
            ("/dev/sda", true),
            ("/dev/sda1", false),
            ("/dev/mtd0", true),
            ("/dev/mtdblock3", true),
            ("/dev/tty", false),
            ("/dev//mmcblk0", true),
            ("/dev/../dev/mmcblk0", false),
        ] {
            assert_eq!(is_boot_medium(path), yes, "{path}");
        }
    }

    #[test]
    fn fuse_otp_and_nvmem_nodes_are_found() {
        for (path, yes) in [
            ("/sys/devices/platform/efuse/fuse_prog", true),
            ("/sys/devices/platform/bus/fuse0/x", true),
            ("/sys/firmware/devicetree/otp0", true),
            ("/sys/bus/nvmem/devices/imx-ocotp0/nvmem", true),
            ("/sys/bus/nvmem/devices/imx-ocotp0/other", false),
            ("/sys/devices/system/cpu/cpu0/online", false),
            ("/sys/class/gpio/export", false),
            ("/tmp/fuse0", false),
        ] {
            assert_eq!(is_fuse_node(path), yes, "{path}");
        }
    }

    #[test]
    fn where_a_redirect_writes_sets_its_risk() {
        for (target, risk) in [
            ("/dev/null", Risk::R0),
            ("/dev/mmcblk0", Risk::R3),
            ("/dev/mtd0", Risk::R3),
            ("/sys/bus/nvmem/devices/a/nvmem", Risk::R3),
            ("/dev/ttyS0", Risk::R2),
            ("/dev/gpiochip0", Risk::R2),
            ("/sys/class/gpio/export", Risk::R2),
            ("/proc/sys/kernel/panic", Risk::R2),
            ("/boot/config.txt", Risk::R2),
            ("/etc/hosts", Risk::R2),
            ("/etc", Risk::R2),
            ("/tmp/out.txt", Risk::R1),
            ("/var/log/x", Risk::R1),
            ("out.txt", Risk::R1),
            ("/proc/meminfo", Risk::R1),
            ("/etcetera/x", Risk::R1),
            ("/tmp/../etc/hosts", Risk::U),
            ("../x", Risk::U),
            ("/tmp/$NAME", Risk::U),
        ] {
            assert_eq!(write_risk(&word(target)), risk, "{target}");
        }
    }

    #[test]
    fn a_target_that_is_not_literal_is_not_known() {
        let w = Word {
            text: "/tmp/*.log".to_owned(),
            dynamic: true,
        };
        assert_eq!(write_risk(&w), Risk::U);
    }
}
