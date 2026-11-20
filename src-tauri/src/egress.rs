//! The egress rule for SSH connections made by the app (DESIGN.md 4.18.1, T44).
//!
//! Two checks guard one connection. This is the first, on what the person typed:
//! it runs before the name is resolved, so a refused name is never looked up. The
//! second is in `serux-transport` and sees the address that will really be
//! connected to. Both use the same whitelist, made for this one request: the
//! target the person filled in, as typed and as resolved.
//!
//! The mode comes from `config.toml` (`network.enabled`); a value that is not
//! recognised is `limited` (DESIGN.md 4.18).

use std::net::SocketAddr;
use std::path::Path;

use serux_network::{Mode, Purpose, Target, Verdict};
use serux_transport::ssh::EgressGuard;

/// The mode in force: the setting in the file, `limited` when there is none or the
/// file cannot be used. A file that cannot be used never opens the network.
pub fn mode_in(home: &Path) -> Mode {
    match serux_store::config::load(home) {
        Ok(loaded) => Mode::parse(&loaded.config.network.enabled),
        Err(_) => Mode::Limited,
    }
}

fn ssh(host: &str, port: u16) -> Target {
    Target::new(host, port, Purpose::Ssh)
}

/// The first check, on the host and port as typed.
pub fn check_typed(mode: Mode, host: &str, port: u16) -> Verdict {
    serux_network::check(mode, &[ssh(host, port)], &ssh(host, port))
}

/// The guard for the transport: the typed target and the address it resolved to.
/// Nothing else is on the list, so a connection to any other address is refused
/// even if some other code path asked for one.
pub fn guard_for(mode: Mode, host: &str, port: u16, resolved: SocketAddr) -> EgressGuard {
    let list = vec![
        ssh(host, port),
        ssh(&resolved.ip().to_string(), resolved.port()),
    ];
    EgressGuard::new(move |target| serux_network::check(mode, &list, target))
}

/// What the dialog is told when a target is refused. Names no target.
pub const REFUSED: &str = "the network settings do not allow connecting to this address";

#[cfg(test)]
mod tests {
    use super::*;
    use serux_network::DenyReason;

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-egress-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_mode(home: &Path, text: &str) {
        std::fs::write(
            home.join("config.toml"),
            format!("schema_version = 1\n[network]\nenabled = \"{text}\"\n"),
        )
        .expect("write");
    }

    #[test]
    fn with_no_settings_file_the_mode_is_limited() {
        let d = Dir::new("none");

        assert_eq!(mode_in(&d.0), Mode::Limited);
    }

    #[test]
    fn the_mode_in_the_file_is_the_one_used() {
        let d = Dir::new("modes");
        for (text, mode) in [
            ("disabled", Mode::Disabled),
            ("limited", Mode::Limited),
            ("full", Mode::Full),
        ] {
            write_mode(&d.0, text);
            assert_eq!(mode_in(&d.0), mode, "{text}");
        }
    }

    #[test]
    fn a_value_that_is_not_recognised_is_limited_not_open() {
        let d = Dir::new("typo");
        write_mode(&d.0, "ful");

        assert_eq!(mode_in(&d.0), Mode::Limited);
    }

    #[test]
    fn a_settings_file_that_cannot_be_used_never_opens_the_network() {
        let d = Dir::new("broken");
        std::fs::write(d.0.join("config.toml"), "[[[").expect("write");

        assert_eq!(mode_in(&d.0), Mode::Limited);
    }

    #[test]
    fn a_settings_file_that_cannot_even_be_read_is_limited_not_open() {
        // A folder where the file should be: reading it fails with an error that is
        // not "not found", which is the case that is not a broken file but a failed read.
        let d = Dir::new("unreadable");
        std::fs::create_dir_all(d.0.join("config.toml")).expect("dir");

        assert_eq!(mode_in(&d.0), Mode::Limited);
    }

    #[test]
    fn the_target_the_person_typed_is_allowed_in_limited_mode() {
        assert_eq!(
            check_typed(Mode::Limited, "thor.example.test", 22),
            Verdict::Allow
        );
    }

    #[test]
    fn disabled_refuses_what_the_person_typed_unless_it_is_this_machine() {
        assert_eq!(
            check_typed(Mode::Disabled, "thor.example.test", 22),
            Verdict::Deny(DenyReason::Offline)
        );
        assert_eq!(check_typed(Mode::Disabled, "127.0.0.1", 22), Verdict::Allow);
        assert_eq!(check_typed(Mode::Disabled, "localhost", 22), Verdict::Allow);
    }

    #[test]
    fn an_empty_host_or_port_zero_is_refused_in_every_mode() {
        for mode in [Mode::Disabled, Mode::Limited, Mode::Full] {
            assert_eq!(
                check_typed(mode, "", 22),
                Verdict::Deny(DenyReason::Invalid)
            );
            assert_eq!(
                check_typed(mode, "host", 0),
                Verdict::Deny(DenyReason::Invalid)
            );
        }
    }

    #[test]
    fn the_guard_lets_through_the_typed_target_and_the_address_it_resolved_to() {
        let resolved: SocketAddr = "203.0.113.9:22".parse().expect("addr");
        let guard = guard_for(Mode::Limited, "thor.example.test", 22, resolved);

        assert_eq!(guard.verdict(&ssh("203.0.113.9", 22)), Verdict::Allow);
        assert_eq!(guard.verdict(&ssh("thor.example.test", 22)), Verdict::Allow);
    }

    #[test]
    fn the_guard_refuses_every_other_address_and_every_other_port() {
        let resolved: SocketAddr = "203.0.113.9:22".parse().expect("addr");
        let guard = guard_for(Mode::Limited, "thor.example.test", 22, resolved);

        assert_eq!(
            guard.verdict(&ssh("203.0.113.10", 22)),
            Verdict::Deny(DenyReason::NotAllowed)
        );
        assert_eq!(
            guard.verdict(&ssh("203.0.113.9", 2222)),
            Verdict::Deny(DenyReason::NotAllowed)
        );
        assert_eq!(
            guard.verdict(&ssh("198.51.100.1", 22)),
            Verdict::Deny(DenyReason::NotAllowed)
        );
    }

    #[test]
    fn a_name_that_resolves_somewhere_unexpected_is_refused_at_the_second_check() {
        // The name was allowed by the first check, but the guard is made for the
        // address it really resolved to; a different address does not pass.
        let resolved: SocketAddr = "203.0.113.9:22".parse().expect("addr");
        let guard = guard_for(Mode::Limited, "thor.example.test", 22, resolved);

        assert_eq!(
            guard.verdict(&ssh("10.9.8.7", 22)),
            Verdict::Deny(DenyReason::NotAllowed)
        );
    }

    #[test]
    fn the_guard_follows_the_mode_it_was_made_with() {
        let resolved: SocketAddr = "203.0.113.9:22".parse().expect("addr");

        assert_eq!(
            guard_for(Mode::Disabled, "thor.example.test", 22, resolved)
                .verdict(&ssh("203.0.113.9", 22)),
            Verdict::Deny(DenyReason::Offline)
        );
        assert_eq!(
            guard_for(Mode::Full, "thor.example.test", 22, resolved)
                .verdict(&ssh("198.51.100.1", 22)),
            Verdict::Allow
        );
    }

    #[test]
    fn a_guard_for_this_machine_works_when_disabled() {
        let resolved: SocketAddr = "127.0.0.1:2222".parse().expect("addr");

        let guard = guard_for(Mode::Disabled, "localhost", 2222, resolved);

        assert_eq!(guard.verdict(&ssh("127.0.0.1", 2222)), Verdict::Allow);
    }

    #[test]
    fn the_refusal_text_names_no_target() {
        assert!(!REFUSED.contains(':'));
        assert!(!REFUSED.chars().any(|c| c.is_ascii_digit()));
    }
}
