//! The hint shown when Linux refuses to open a serial port (F-SER-09, AC-15, T28).
//!
//! Ubuntu gives serial devices to the `dialout` group. A user who is not in it
//! gets "permission denied" and does not know why. The hint is a command the
//! user can copy, so the user name inside it has to be safe to paste into a
//! shell: a name that is not is left out, and the hint falls back to the
//! `$USER` variable, which the shell fills in itself.

/// The group that owns serial devices on Ubuntu and Debian.
pub const SERIAL_GROUP: &str = "dialout";

/// What the UI shows for a permission failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionHint {
    /// A command to copy. Needs `sudo` and a new login to take effect.
    pub command: String,
    /// True when the user has to log out and in again for the group to apply.
    pub needs_relogin: bool,
}

/// POSIX portable user names: letters, digits, `_`, `.`, `-`, not starting with
/// `-`. Anything else could change what a pasted command does.
fn is_safe_user_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    name.len() <= 32
        && first != '-'
        && std::iter::once(first)
            .chain(chars)
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// The hint for `user_name` on Linux. Returns `None` on other platforms, where
/// the group does not exist.
pub fn hint_for(is_linux: bool, user_name: Option<&str>) -> Option<PermissionHint> {
    if !is_linux {
        return None;
    }
    // A name that is not plainly safe is not pasted into the command. The shell
    // fills `$USER` in by itself, quoted so nothing in it is split or expanded.
    let who = match user_name {
        Some(name) if is_safe_user_name(name) => name.to_owned(),
        _ => "\"$USER\"".to_owned(),
    };
    Some(PermissionHint {
        command: format!("sudo usermod -aG {SERIAL_GROUP} {who}"),
        needs_relogin: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(user: Option<&str>) -> String {
        hint_for(true, user).expect("linux gets a hint").command
    }

    #[test]
    fn linux_gets_the_usermod_command_for_the_current_user() {
        assert_eq!(cmd(Some("patrick")), "sudo usermod -aG dialout patrick");
    }

    #[test]
    fn the_command_adds_to_the_group_and_never_replaces_the_user_groups() {
        // Without -a, usermod -G would drop every other group of the user.
        assert!(cmd(Some("patrick")).contains(" -aG "));
    }

    #[test]
    fn other_platforms_get_no_hint() {
        assert_eq!(hint_for(false, Some("patrick")), None);
    }

    #[test]
    fn a_group_change_needs_a_new_login() {
        assert!(hint_for(true, Some("patrick")).expect("hint").needs_relogin);
    }

    #[test]
    fn without_a_user_name_the_shell_variable_is_used() {
        assert_eq!(cmd(None), "sudo usermod -aG dialout \"$USER\"");
    }

    #[test]
    fn ordinary_user_names_are_kept() {
        for name in ["a", "zhang.san", "user_01", "dev-ops", "A1"] {
            assert_eq!(
                cmd(Some(name)),
                format!("sudo usermod -aG dialout {name}"),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_that_could_change_the_command_is_never_pasted_into_it() {
        for name in [
            "x; rm -rf ~",
            "x && reboot",
            "$(id)",
            "`id`",
            "a b",
            "a\nb",
            "-R",
            "--help",
            "x|y",
            "a'b",
            "a\"b",
            "",
            "\u{5f20}\u{4e09}",
        ] {
            let c = cmd(Some(name));
            assert_eq!(c, "sudo usermod -aG dialout \"$USER\"", "{name:?}");
        }
    }

    #[test]
    fn an_overlong_name_is_not_used() {
        let long = "a".repeat(33);

        assert_eq!(cmd(Some(&long)), "sudo usermod -aG dialout \"$USER\"");
        assert_eq!(
            cmd(Some(&"a".repeat(32))),
            format!("sudo usermod -aG dialout {}", "a".repeat(32))
        );
    }

    #[test]
    fn the_group_name_is_dialout() {
        assert_eq!(SERIAL_GROUP, "dialout");
    }
}
