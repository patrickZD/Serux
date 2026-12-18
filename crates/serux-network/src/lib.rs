//! Single egress check for all network access (DESIGN.md 4.18, 4.18.1, RL-13,
//! RL-24, ADR-0029).
//!
//! `check` only decides. It does not resolve names, connect, read settings or
//! write the audit: the caller does those, and is the only one who knows the
//! target text to put in the record. The reason it returns names no target.

mod dial;

pub use dial::{classify_addr, vet, AddrClass, DialDeny, HostPort, Pins};

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// What the connection is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Ssh,
    /// A request to a model endpoint (DESIGN.md 4.10.3, v0.2).
    Model,
    /// A request to a search service (DESIGN.md 4.18.2, v0.2.1).
    WebSearch,
    /// A page read for the AI, any site the user approved (DESIGN.md 4.18.2).
    WebFetch,
    /// The check for a newer Serux and its download (ADR-0073). The targets are fixed in this
    /// crate ([`update_whitelist`]); no setting, model output or page can add one.
    Update,
}

impl Purpose {
    /// The word written in the audit record.
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Ssh => "ssh",
            Purpose::Model => "model",
            Purpose::WebSearch => "web_search",
            Purpose::WebFetch => "web_fetch",
            Purpose::Update => "update",
        }
    }
}

/// The host the update check starts at: the release page of this project.
pub const UPDATE_HOST: &str = "github.com";
/// Where GitHub sends a release download to. Both names are in use; a download follows a
/// redirect to one of them.
const UPDATE_DOWNLOAD_HOSTS: [&str; 2] = [
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// The only targets `Purpose::Update` may reach in `Limited` mode (ADR-0073 D1, D2). They
/// are written here and nowhere else, so the update check cannot become a way around the
/// whitelist (RL-13, RL-24).
pub fn update_whitelist() -> Vec<Target> {
    std::iter::once(UPDATE_HOST)
        .chain(UPDATE_DOWNLOAD_HOSTS)
        .map(|host| Target::new(host, 443, Purpose::Update))
        .collect()
}

/// `network.enabled` (DESIGN.md 4.18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Loopback only.
    Disabled,
    /// Only what is on the whitelist. The default.
    #[default]
    Limited,
    /// No limit. For development and experiments only.
    Full,
}

impl Mode {
    /// Read the setting. A value that is not recognised means `Limited`: a typo
    /// must not open the network, and must not close it either.
    pub fn parse(text: &str) -> Mode {
        match text.trim().to_ascii_lowercase().as_str() {
            "disabled" => Mode::Disabled,
            "full" => Mode::Full,
            _ => Mode::Limited,
        }
    }
}

/// Where a connection is going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub purpose: Purpose,
}

impl Target {
    pub fn new(host: &str, port: u16, purpose: Purpose) -> Self {
        Self {
            host: host.to_owned(),
            port,
            purpose,
        }
    }
}

/// Why a target was refused. No target text in it, so it is safe in any log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// The mode allows loopback only and this is not loopback.
    Offline,
    /// Not on the whitelist.
    NotAllowed,
    /// Not a usable target: no host, odd characters, or port 0.
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(DenyReason),
}

impl Verdict {
    pub fn is_allowed(self) -> bool {
        self == Verdict::Allow
    }
}

/// A host in a form two spellings of one place share: trimmed, lower case, no
/// trailing dot, and an address as the address it is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Name(String),
    Addr(IpAddr),
}

fn place_of(host: &str) -> Option<Place> {
    let host = host.trim();
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    // `[::1]` is how an address is written in a URL; the brackets are not part of
    // it. Brackets around anything that is not an address are not a host at all.
    if host.starts_with('[') || host.ends_with(']') {
        let inner = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'))?;
        return inner.parse::<IpAddr>().ok().map(|a| Place::Addr(unmap(a)));
    }
    let bare = host;
    if let Ok(addr) = bare.parse::<IpAddr>() {
        return Some(Place::Addr(unmap(addr)));
    }
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    Some(Place::Name(name))
}

/// An IPv4 address written as IPv6 (`::ffff:a.b.c.d`) is the IPv4 address.
fn unmap(addr: IpAddr) -> IpAddr {
    match addr {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        other => other,
    }
}

fn is_loopback(place: &Place) -> bool {
    match place {
        Place::Name(n) => n == "localhost",
        Place::Addr(IpAddr::V4(a)) => a.octets()[0] == 127 && *a != Ipv4Addr::UNSPECIFIED,
        Place::Addr(IpAddr::V6(a)) => *a == Ipv6Addr::LOCALHOST,
    }
}

/// Decide whether `target` may be connected to under `mode`. `whitelist` is the
/// list of targets that are allowed in `Limited` mode.
pub fn check(mode: Mode, whitelist: &[Target], target: &Target) -> Verdict {
    // A target that is not a target is refused in every mode, `Full` too: the
    // system resolver turns an empty name into this machine.
    let Some(place) = place_of(&target.host) else {
        return Verdict::Deny(DenyReason::Invalid);
    };
    if target.port == 0 {
        return Verdict::Deny(DenyReason::Invalid);
    }
    match mode {
        Mode::Full => Verdict::Allow,
        Mode::Disabled => {
            if is_loopback(&place) {
                Verdict::Allow
            } else {
                Verdict::Deny(DenyReason::Offline)
            }
        }
        Mode::Limited => {
            let listed = whitelist.iter().any(|w| {
                w.port == target.port
                    && w.purpose == target.purpose
                    && place_of(&w.host).as_ref() == Some(&place)
            });
            if listed {
                Verdict::Allow
            } else {
                Verdict::Deny(DenyReason::NotAllowed)
            }
        }
    }
}

/// Decide whether the proxy the user configured may be connected to (ADR-0052 P4,
/// DESIGN.md 4.18.2). The target is judged by [`check`] and the proxy here, once
/// each. A proxy is something the user typed, so `Limited` lets it through;
/// `Disabled` allows loopback only, like any other connection.
pub fn check_proxy(mode: Mode, host: &str, port: u16, purpose: Purpose) -> Verdict {
    let proxy = Target::new(host, port, purpose);
    check(mode, std::slice::from_ref(&proxy), &proxy)
}

/// Whether `host` is this machine, as [`check`] reads it: `localhost`, a
/// `127.0.0.0/8` address or `::1`. A name that only looks like one is not.
pub fn is_loopback_host(host: &str) -> bool {
    place_of(host).is_some_and(|place| is_loopback(&place))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ssh(host: &str, port: u16) -> Target {
        Target::new(host, port, Purpose::Ssh)
    }

    fn allowed(mode: Mode, list: &[Target], t: &Target) -> bool {
        check(mode, list, t).is_allowed()
    }

    #[test]
    fn the_update_purpose_is_written_as_update_in_the_audit() {
        assert_eq!(Purpose::Update.as_str(), "update");
    }

    #[test]
    fn the_update_targets_are_the_fixed_github_hosts_on_https_and_nothing_else() {
        let list = update_whitelist();

        assert!(!list.is_empty());
        for t in &list {
            assert_eq!(t.purpose, Purpose::Update);
            assert_eq!(t.port, 443);
        }
        assert!(allowed(
            Mode::Limited,
            &list,
            &Target::new(UPDATE_HOST, 443, Purpose::Update)
        ));
        assert!(!allowed(
            Mode::Limited,
            &list,
            &Target::new("example.test", 443, Purpose::Update)
        ));
        assert!(!allowed(
            Mode::Limited,
            &list,
            &Target::new(UPDATE_HOST, 80, Purpose::Update)
        ));
    }

    #[test]
    fn the_update_whitelist_cannot_be_used_by_another_purpose() {
        let list = update_whitelist();

        for purpose in [
            Purpose::Ssh,
            Purpose::Model,
            Purpose::WebSearch,
            Purpose::WebFetch,
        ] {
            assert!(
                !allowed(
                    Mode::Limited,
                    &list,
                    &Target::new(UPDATE_HOST, 443, purpose)
                ),
                "{purpose:?}"
            );
        }
    }

    #[test]
    fn another_purposes_whitelist_does_not_open_the_update_host() {
        let model = [Target::new(UPDATE_HOST, 443, Purpose::Model)];

        assert!(!allowed(
            Mode::Limited,
            &model,
            &Target::new(UPDATE_HOST, 443, Purpose::Update)
        ));
    }

    #[test]
    fn a_disabled_network_refuses_the_update_host() {
        let list = update_whitelist();

        assert_eq!(
            check(
                Mode::Disabled,
                &list,
                &Target::new(UPDATE_HOST, 443, Purpose::Update)
            ),
            Verdict::Deny(DenyReason::Offline)
        );
    }

    #[test]
    fn the_default_mode_is_limited() {
        assert_eq!(Mode::default(), Mode::Limited);
    }

    #[test]
    fn the_setting_is_read_as_the_design_spells_it() {
        assert_eq!(Mode::parse("disabled"), Mode::Disabled);
        assert_eq!(Mode::parse("limited"), Mode::Limited);
        assert_eq!(Mode::parse("full"), Mode::Full);
        assert_eq!(Mode::parse("  FULL "), Mode::Full);
        assert_eq!(Mode::parse("Disabled"), Mode::Disabled);
    }

    #[test]
    fn a_value_that_is_not_recognised_is_limited_and_neither_opens_nor_closes_the_network() {
        for text in ["", "on", "off", "enabled", "true", "fulll", "limted"] {
            assert_eq!(Mode::parse(text), Mode::Limited, "{text:?}");
        }
    }

    #[test]
    fn a_listed_target_is_allowed_in_limited_mode() {
        let list = [ssh("10.0.0.5", 22)];

        assert_eq!(
            check(Mode::Limited, &list, &ssh("10.0.0.5", 22)),
            Verdict::Allow
        );
    }

    #[test]
    fn a_target_that_is_not_listed_is_refused_as_not_allowed() {
        let list = [ssh("10.0.0.5", 22)];

        assert_eq!(
            check(Mode::Limited, &list, &ssh("203.0.113.9", 22)),
            Verdict::Deny(DenyReason::NotAllowed)
        );
    }

    #[test]
    fn nothing_is_allowed_in_limited_mode_when_the_list_is_empty() {
        assert!(!allowed(Mode::Limited, &[], &ssh("10.0.0.5", 22)));
        assert!(!allowed(Mode::Limited, &[], &ssh("localhost", 22)));
        assert!(!allowed(Mode::Limited, &[], &ssh("127.0.0.1", 22)));
    }

    #[test]
    fn the_port_has_to_match_as_well_as_the_host() {
        let list = [ssh("10.0.0.5", 22)];

        assert!(!allowed(Mode::Limited, &list, &ssh("10.0.0.5", 2222)));
        assert!(!allowed(Mode::Limited, &list, &ssh("10.0.0.5", 23)));
    }

    #[test]
    fn a_host_is_compared_without_regard_to_case_spaces_or_a_trailing_dot() {
        let list = [ssh("Thor.Example.Test", 22)];

        for spelling in [
            "thor.example.test",
            "THOR.EXAMPLE.TEST",
            "  thor.example.test  ",
            "thor.example.test.",
        ] {
            assert!(
                allowed(Mode::Limited, &list, &ssh(spelling, 22)),
                "{spelling:?}"
            );
        }
    }

    #[test]
    fn a_name_on_the_list_does_not_stand_for_the_address_it_would_resolve_to() {
        let list = [ssh("thor.example.test", 22)];

        assert!(!allowed(Mode::Limited, &list, &ssh("10.0.0.5", 22)));
    }

    #[test]
    fn an_address_on_the_list_does_not_stand_for_a_name() {
        let list = [ssh("10.0.0.5", 22)];

        assert!(!allowed(
            Mode::Limited,
            &list,
            &ssh("thor.example.test", 22)
        ));
    }

    #[test]
    fn two_spellings_of_one_ipv6_address_are_one_place() {
        let list = [ssh("2001:db8::1", 22)];

        assert!(allowed(
            Mode::Limited,
            &list,
            &ssh("2001:0db8:0000:0000:0000:0000:0000:0001", 22)
        ));
        assert!(allowed(Mode::Limited, &list, &ssh("[2001:db8::1]", 22)));
        assert!(allowed(Mode::Limited, &list, &ssh("2001:DB8::1", 22)));
        assert!(!allowed(Mode::Limited, &list, &ssh("2001:db8::2", 22)));
    }

    #[test]
    fn an_ipv4_address_written_as_ipv6_is_the_ipv4_address() {
        let list = [ssh("10.0.0.5", 22)];

        assert!(allowed(Mode::Limited, &list, &ssh("::ffff:10.0.0.5", 22)));
        assert!(allowed(
            Mode::Limited,
            &[ssh("::ffff:10.0.0.5", 22)],
            &ssh("10.0.0.5", 22)
        ));
        assert!(!allowed(Mode::Limited, &list, &ssh("::ffff:10.0.0.6", 22)));
    }

    #[test]
    fn a_spelling_of_the_address_that_looks_different_is_not_fooled_by_leading_zeros() {
        // "010.0.0.5" does not parse as an address; it is treated as a name, which
        // is not the listed address.
        let list = [ssh("10.0.0.5", 22)];

        assert!(!allowed(Mode::Limited, &list, &ssh("010.0.0.5", 22)));
    }

    #[test]
    fn loopback_in_limited_mode_still_has_to_be_listed() {
        assert!(!allowed(
            Mode::Limited,
            &[ssh("10.0.0.5", 22)],
            &ssh("127.0.0.1", 22)
        ));
        assert!(allowed(
            Mode::Limited,
            &[ssh("127.0.0.1", 22)],
            &ssh("127.0.0.1", 22)
        ));
    }

    #[test]
    fn disabled_allows_loopback_and_nothing_else() {
        for host in [
            "localhost",
            "LOCALHOST",
            "localhost.",
            "127.0.0.1",
            "127.1.2.3",
            "::1",
            "[::1]",
            "0:0:0:0:0:0:0:1",
        ] {
            assert!(allowed(Mode::Disabled, &[], &ssh(host, 22)), "{host}");
        }
        for host in [
            "10.0.0.5",
            "thor.example.test",
            "0.0.0.0",
            "128.0.0.1",
            "::",
            "::2",
            "localhost.example.test",
            "notlocalhost",
        ] {
            assert_eq!(
                check(Mode::Disabled, &[ssh(host, 22)], &ssh(host, 22)),
                Verdict::Deny(DenyReason::Offline),
                "{host}"
            );
        }
    }

    #[test]
    fn disabled_ignores_the_whitelist() {
        let list = [ssh("10.0.0.5", 22)];

        assert!(!allowed(Mode::Disabled, &list, &ssh("10.0.0.5", 22)));
    }

    #[test]
    fn disabled_allows_loopback_on_any_port() {
        assert!(allowed(Mode::Disabled, &[], &ssh("127.0.0.1", 2222)));
    }

    #[test]
    fn full_allows_any_usable_target() {
        assert!(allowed(Mode::Full, &[], &ssh("203.0.113.9", 22)));
        assert!(allowed(Mode::Full, &[], &ssh("thor.example.test", 65535)));
    }

    #[test]
    fn a_target_that_is_not_one_is_refused_in_every_mode_full_included() {
        let bad = [
            ssh("", 22),
            ssh("   ", 22),
            ssh(".", 22),
            ssh("host name", 22),
            ssh("host\tname", 22),
            ssh("host\nname", 22),
            ssh("host\u{0}name", 22),
            ssh("[]", 22),
            ssh("10.0.0.5", 0),
        ];
        for mode in [Mode::Disabled, Mode::Limited, Mode::Full] {
            for t in &bad {
                assert_eq!(
                    check(mode, std::slice::from_ref(t), t),
                    Verdict::Deny(DenyReason::Invalid),
                    "{mode:?} {t:?}"
                );
            }
        }
    }

    #[test]
    fn brackets_around_something_that_is_not_an_address_are_not_a_host() {
        for host in [
            "[example.test]",
            "[10.0.0.5",
            "10.0.0.5]",
            "[[::1]]",
            "[ ::1 ]",
        ] {
            assert_eq!(
                check(Mode::Full, &[], &ssh(host, 22)),
                Verdict::Deny(DenyReason::Invalid),
                "{host}"
            );
        }
    }

    #[test]
    fn an_empty_host_on_the_list_does_not_let_an_empty_host_in() {
        assert!(!allowed(Mode::Limited, &[ssh("", 22)], &ssh("", 22)));
    }

    #[test]
    fn the_use_has_to_match_too() {
        // Only one use exists today; this pins that the field is compared, so a
        // second use added later cannot ride on an entry made for the first.
        let list = [ssh("10.0.0.5", 22)];

        assert!(allowed(
            Mode::Limited,
            &list,
            &Target::new("10.0.0.5", 22, Purpose::Ssh)
        ));
        assert_eq!(Purpose::Ssh.as_str(), "ssh");
    }

    #[test]
    fn a_reason_names_no_target() {
        for reason in [
            DenyReason::Offline,
            DenyReason::NotAllowed,
            DenyReason::Invalid,
        ] {
            let text = format!("{reason:?}");
            assert!(!text.contains("10.0.0.5") && !text.contains(':'), "{text}");
        }
    }

    #[test]
    fn each_target_in_a_long_list_is_found_not_only_the_first() {
        let list: Vec<Target> = (1..=50).map(|i| ssh(&format!("10.0.0.{i}"), 22)).collect();

        assert!(allowed(Mode::Limited, &list, &ssh("10.0.0.50", 22)));
        assert!(allowed(Mode::Limited, &list, &ssh("10.0.0.1", 22)));
        assert!(!allowed(Mode::Limited, &list, &ssh("10.0.0.51", 22)));
    }

    fn model(host: &str, port: u16) -> Target {
        Target::new(host, port, Purpose::Model)
    }

    #[test]
    fn the_model_purpose_is_written_as_model_in_the_audit() {
        assert_eq!(Purpose::Model.as_str(), "model");
    }

    #[test]
    fn the_web_purposes_are_written_as_the_design_spells_them() {
        assert_eq!(Purpose::WebSearch.as_str(), "web_search");
        assert_eq!(Purpose::WebFetch.as_str(), "web_fetch");
    }

    #[test]
    fn a_search_service_entry_does_not_open_web_fetch_or_the_other_uses() {
        let web = |p, host: &str| Target::new(host, 443, p);
        let list = [web(Purpose::WebSearch, "search.example.com")];

        for other in [Purpose::WebFetch, Purpose::Model, Purpose::Ssh] {
            assert_eq!(
                check(Mode::Limited, &list, &web(other, "search.example.com")),
                Verdict::Deny(DenyReason::NotAllowed),
                "{other:?}"
            );
        }
        assert!(allowed(
            Mode::Limited,
            &list,
            &web(Purpose::WebSearch, "search.example.com")
        ));
    }

    #[test]
    fn web_fetch_in_disabled_mode_reaches_loopback_only() {
        let fetch = |host: &str| Target::new(host, 80, Purpose::WebFetch);

        assert!(allowed(Mode::Disabled, &[], &fetch("127.0.0.1")));
        assert!(!allowed(Mode::Disabled, &[], &fetch("docs.example.com")));
    }

    #[test]
    fn a_model_endpoint_needs_its_own_whitelist_entry_in_limited_mode() {
        let list = [model("api.example.com", 443)];
        assert!(allowed(
            Mode::Limited,
            &list,
            &model("api.example.com", 443)
        ));
        assert!(!allowed(
            Mode::Limited,
            &list,
            &model("api.example.com", 8443)
        ));
        assert!(!allowed(Mode::Limited, &[], &model("api.example.com", 443)));
    }

    #[test]
    fn an_ssh_whitelist_entry_does_not_open_a_model_connection() {
        let list = [ssh("api.example.com", 443)];
        assert!(!allowed(
            Mode::Limited,
            &list,
            &model("api.example.com", 443)
        ));
        let list = [model("api.example.com", 443)];
        assert!(!allowed(Mode::Limited, &list, &ssh("api.example.com", 443)));
    }

    #[test]
    fn disabled_mode_lets_a_model_reach_only_loopback() {
        assert!(allowed(Mode::Disabled, &[], &model("127.0.0.1", 11434)));
        assert!(allowed(Mode::Disabled, &[], &model("localhost", 11434)));
        assert!(!allowed(
            Mode::Disabled,
            &[],
            &model("api.example.com", 443)
        ));
    }

    fn proxy_ok(mode: Mode, host: &str, port: u16) -> bool {
        check_proxy(mode, host, port, Purpose::WebFetch).is_allowed()
    }

    #[test]
    fn a_configured_proxy_is_allowed_in_limited_and_full_mode() {
        assert!(proxy_ok(Mode::Limited, "proxy.corp.test", 3128));
        assert!(proxy_ok(Mode::Limited, "127.0.0.1", 7890));
        assert!(proxy_ok(Mode::Full, "10.0.0.9", 3128));
    }

    #[test]
    fn in_disabled_mode_only_a_loopback_proxy_is_allowed() {
        assert!(proxy_ok(Mode::Disabled, "127.0.0.1", 7890));
        assert!(proxy_ok(Mode::Disabled, "localhost", 7890));
        assert!(proxy_ok(Mode::Disabled, "[::1]", 7890));
        assert!(!proxy_ok(Mode::Disabled, "proxy.corp.test", 3128));
        assert!(!proxy_ok(Mode::Disabled, "10.0.0.9", 3128));
        assert_eq!(
            check_proxy(Mode::Disabled, "10.0.0.9", 3128, Purpose::WebSearch),
            Verdict::Deny(DenyReason::Offline)
        );
    }

    #[test]
    fn a_proxy_that_is_not_an_address_is_refused_in_every_mode() {
        for mode in [Mode::Disabled, Mode::Limited, Mode::Full] {
            assert!(!proxy_ok(mode, "", 3128));
            assert!(!proxy_ok(mode, "127.0.0.1", 0));
        }
    }

    #[test]
    fn a_proxy_entry_does_not_open_the_proxy_as_a_target() {
        // The proxy is judged on its own; it does not join the target whitelist.
        let target = Target::new("proxy.corp.test", 3128, Purpose::WebFetch);
        assert!(!check(Mode::Limited, &[], &target).is_allowed());
    }

    #[test]
    fn loopback_hosts_are_named_the_way_check_reads_them() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.8.9.1",
            "[::1]",
            "::1",
        ] {
            assert!(is_loopback_host(host), "{host}");
        }
        for host in [
            "",
            "0.0.0.0",
            "10.0.0.1",
            "example.com",
            "[::2]",
            "127.0.0.1.evil",
        ] {
            assert!(!is_loopback_host(host), "{host}");
        }
    }
}
