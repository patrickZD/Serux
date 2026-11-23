//! Second check for `web_fetch`: the addresses a name resolved to
//! (DESIGN.md 4.18.2, RL-24, AC-113).
//!
//! `check` decides on the name the user or the model wrote. A name can still
//! resolve to this machine or to the LAN, so the caller resolves it, passes the
//! answer here, and connects only to what comes back. Nothing here resolves or
//! connects: the HTTP client's resolver hook calls `Pins::pin` and hands the
//! returned addresses to the socket layer, which never resolves again.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use crate::{place_of, unmap, Mode, Place};

/// What kind of place an address is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddrClass {
    /// Routable on the public internet.
    Public,
    Loopback,
    /// RFC 1918, `fc00::/7`, carrier-grade NAT.
    Private,
    LinkLocal,
    /// Unspecified, multicast, documentation, benchmarking, future use.
    Reserved,
}

/// Why a resolved address set was refused. No target text, safe in any log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialDeny {
    /// The name resolved to nothing.
    NoAddress,
    /// At least one address is not public and the target is not an exception.
    Private,
    /// The mode is `Disabled` and an address is not loopback.
    Offline,
}

/// A `host:port` the user listed in `allow_private_hosts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPort {
    host: String,
    port: u16,
}

impl HostPort {
    pub fn new(host: &str, port: u16) -> Self {
        Self {
            host: host.to_owned(),
            port,
        }
    }
}

/// Classify one address. An IPv6 address that carries an IPv4 address
/// (mapped, NAT64, 6to4) is classified as that IPv4 address.
pub fn classify_addr(addr: IpAddr) -> AddrClass {
    match addr {
        IpAddr::V4(a) => classify_v4(a),
        IpAddr::V6(a) => match embedded_v4(a) {
            Some(v4) => classify_v4(v4),
            None => classify_v6(a),
        },
    }
}

fn classify_v4(a: Ipv4Addr) -> AddrClass {
    let [o0, o1, o2, _] = a.octets();
    match (o0, o1, o2) {
        (127, _, _) => AddrClass::Loopback,
        (10, _, _) | (192, 168, _) | (172, 16..=31, _) | (100, 64..=127, _) => AddrClass::Private,
        (169, 254, _) => AddrClass::LinkLocal,
        // This network, multicast, future use and broadcast (0/8, 224/4, 240/4),
        // then the documentation, protocol and benchmarking blocks.
        (0, _, _) | (224..=255, _, _) => AddrClass::Reserved,
        (192, 0, 0 | 2) | (198, 51, 100) | (203, 0, 113) | (198, 18 | 19, _) => AddrClass::Reserved,
        _ => AddrClass::Public,
    }
}

/// The IPv4 address an IPv6 address carries: IPv4-mapped, NAT64 (`64:ff9b::/96`)
/// and 6to4 (`2002::/16`). Judging the carried address closes the way round the
/// IPv4 rules through an IPv6 spelling.
fn embedded_v4(a: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = a.segments();
    let low = |hi: u16, lo: u16| {
        let [a, b] = hi.to_be_bytes();
        let [c, d] = lo.to_be_bytes();
        Ipv4Addr::new(a, b, c, d)
    };
    if let Some(v4) = a.to_ipv4_mapped() {
        Some(v4)
    } else if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0; 4] {
        Some(low(s[6], s[7]))
    } else if s[0] == 0x2002 {
        Some(low(s[1], s[2]))
    } else {
        None
    }
}

fn classify_v6(a: Ipv6Addr) -> AddrClass {
    let s = a.segments();
    if a == Ipv6Addr::LOCALHOST {
        AddrClass::Loopback
    } else if s[..6] == [0; 6] || s[0] == 0x2001 && (s[1] == 0 || s[1] == 0x0db8) {
        // `::`, the deprecated IPv4-compatible form, Teredo and documentation.
        AddrClass::Reserved
    } else if s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfec0 {
        AddrClass::Private
    } else if s[0] & 0xffc0 == 0xfe80 {
        AddrClass::LinkLocal
    } else if s[0] & 0xff00 == 0xff00 {
        AddrClass::Reserved
    } else {
        AddrClass::Public
    }
}

/// Decide whether a connection may go to every address in `resolved`.
/// All-or-nothing: one bad address in a mixed answer refuses the lot, so a
/// resolver cannot hide a private address behind a public one.
pub fn vet(
    mode: Mode,
    host: &str,
    port: u16,
    resolved: &[IpAddr],
    exceptions: &[HostPort],
) -> Result<Vec<SocketAddr>, DialDeny> {
    let place = place_of(host).ok_or(DialDeny::NoAddress)?;
    if resolved.is_empty() {
        return Err(DialDeny::NoAddress);
    }
    let listed = exceptions
        .iter()
        .any(|e| e.port == port && place_of(&e.host).as_ref() == Some(&place));
    for addr in resolved {
        match (mode, classify_addr(*addr)) {
            // `Disabled` is loopback only, and no exception widens it.
            (Mode::Disabled, AddrClass::Loopback) => {}
            (Mode::Disabled, _) => return Err(DialDeny::Offline),
            (_, AddrClass::Public) => {}
            _ if listed => {}
            _ => return Err(DialDeny::Private),
        }
    }
    Ok(resolved
        .iter()
        .map(|a| SocketAddr::new(unmap(*a), port))
        .collect())
}

/// The first vetted answer per host, kept for one fetch. A later resolution of
/// the same host and port gets the first answer back, whatever the resolver
/// says now (DNS rebinding).
#[derive(Debug, Default)]
pub struct Pins {
    pinned: HashMap<(String, u16), Vec<SocketAddr>>,
}

impl Pins {
    pub fn new() -> Self {
        Self::default()
    }

    /// The answer already pinned for this host and port, if any: a caller that
    /// has it need not resolve the name again.
    pub fn get(&self, host: &str, port: u16) -> Option<Vec<SocketAddr>> {
        let key = (pin_key(&place_of(host)?), port);
        self.pinned.get(&key).cloned()
    }

    pub fn pin(
        &mut self,
        mode: Mode,
        host: &str,
        port: u16,
        resolved: &[IpAddr],
        exceptions: &[HostPort],
    ) -> Result<Vec<SocketAddr>, DialDeny> {
        let key = (pin_key(&place_of(host).ok_or(DialDeny::NoAddress)?), port);
        if let Some(first) = self.pinned.get(&key) {
            return Ok(first.clone());
        }
        // A refused answer is not stored: the next resolution is judged afresh.
        let vetted = vet(mode, host, port, resolved, exceptions)?;
        self.pinned.insert(key, vetted.clone());
        Ok(vetted)
    }
}

fn pin_key(place: &Place) -> String {
    match place {
        Place::Name(name) => name.clone(),
        Place::Addr(addr) => addr.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn sock(text: &str, port: u16) -> SocketAddr {
        SocketAddr::new(ip(text), port)
    }

    #[test]
    fn addresses_are_classified_by_range() {
        let cases = [
            ("93.184.216.34", AddrClass::Public),
            ("8.8.8.8", AddrClass::Public),
            ("2606:4700:4700::1111", AddrClass::Public),
            ("127.0.0.1", AddrClass::Loopback),
            ("127.255.255.254", AddrClass::Loopback),
            ("::1", AddrClass::Loopback),
            ("10.0.0.1", AddrClass::Private),
            ("172.16.0.1", AddrClass::Private),
            ("172.31.255.255", AddrClass::Private),
            ("192.168.1.1", AddrClass::Private),
            ("100.64.0.1", AddrClass::Private),
            ("fc00::1", AddrClass::Private),
            ("fd12:3456::1", AddrClass::Private),
            ("169.254.1.1", AddrClass::LinkLocal),
            ("fe80::1", AddrClass::LinkLocal),
            ("0.0.0.0", AddrClass::Reserved),
            ("::", AddrClass::Reserved),
            ("224.0.0.1", AddrClass::Reserved),
            ("ff02::1", AddrClass::Reserved),
            ("240.0.0.1", AddrClass::Reserved),
            ("255.255.255.255", AddrClass::Reserved),
            ("192.0.2.1", AddrClass::Reserved),
            ("198.51.100.1", AddrClass::Reserved),
            ("203.0.113.1", AddrClass::Reserved),
            ("198.18.0.1", AddrClass::Reserved),
            ("2001:db8::1", AddrClass::Reserved),
        ];
        for (text, want) in cases {
            assert_eq!(classify_addr(ip(text)), want, "{text}");
        }
    }

    #[test]
    fn the_range_edges_are_exact() {
        assert_eq!(classify_addr(ip("172.15.255.255")), AddrClass::Public);
        assert_eq!(classify_addr(ip("172.32.0.0")), AddrClass::Public);
        assert_eq!(classify_addr(ip("100.63.255.255")), AddrClass::Public);
        assert_eq!(classify_addr(ip("100.128.0.0")), AddrClass::Public);
        assert_eq!(classify_addr(ip("169.253.255.255")), AddrClass::Public);
        assert_eq!(classify_addr(ip("11.0.0.1")), AddrClass::Public);
    }

    #[test]
    fn an_ipv6_address_that_carries_ipv4_is_judged_as_the_ipv4_address() {
        let cases = [
            ("::ffff:127.0.0.1", AddrClass::Loopback),
            ("::ffff:10.0.0.1", AddrClass::Private),
            ("::ffff:169.254.169.254", AddrClass::LinkLocal),
            ("::ffff:8.8.8.8", AddrClass::Public),
            ("64:ff9b::a00:1", AddrClass::Private),
            ("64:ff9b::808:808", AddrClass::Public),
            ("2002:7f00:1::1", AddrClass::Loopback),
            ("2002:0808:0808::1", AddrClass::Public),
        ];
        for (text, want) in cases {
            assert_eq!(classify_addr(ip(text)), want, "{text}");
        }
    }

    #[test]
    fn a_public_answer_is_returned_with_the_port() {
        let got = vet(
            Mode::Limited,
            "example.test",
            443,
            &[ip("93.184.216.34")],
            &[],
        );

        assert_eq!(got, Ok(vec![sock("93.184.216.34", 443)]));
    }

    #[test]
    fn a_private_answer_is_refused_before_any_connection() {
        for text in [
            "127.0.0.1",
            "10.1.2.3",
            "169.254.169.254",
            "::ffff:192.168.0.9",
        ] {
            let got = vet(Mode::Limited, "example.test", 443, &[ip(text)], &[]);
            assert_eq!(got, Err(DialDeny::Private), "{text}");
        }
    }

    #[test]
    fn one_private_address_in_a_mixed_answer_refuses_the_lot() {
        let mixed = [ip("93.184.216.34"), ip("10.0.0.5")];

        assert_eq!(
            vet(Mode::Limited, "example.test", 443, &mixed, &[]),
            Err(DialDeny::Private)
        );
    }

    #[test]
    fn an_empty_answer_is_refused() {
        assert_eq!(
            vet(Mode::Limited, "example.test", 443, &[], &[]),
            Err(DialDeny::NoAddress)
        );
    }

    #[test]
    fn a_listed_host_and_port_may_resolve_to_a_private_address() {
        let listed = [HostPort::new("NAS.lan.", 8080)];
        let nas = [ip("192.168.1.20")];

        assert_eq!(
            vet(Mode::Limited, "nas.lan", 8080, &nas, &listed),
            Ok(vec![sock("192.168.1.20", 8080)])
        );
    }

    #[test]
    fn the_exception_is_for_that_host_and_that_port_only() {
        let listed = [HostPort::new("nas.lan", 8080)];
        let nas = [ip("192.168.1.20")];

        assert_eq!(
            vet(Mode::Limited, "nas.lan", 8081, &nas, &listed),
            Err(DialDeny::Private)
        );
        assert_eq!(
            vet(Mode::Limited, "other.lan", 8080, &nas, &listed),
            Err(DialDeny::Private)
        );
    }

    #[test]
    fn an_address_literal_can_be_listed_too() {
        let listed = [HostPort::new("10.0.0.5", 8080)];

        assert!(vet(Mode::Limited, "10.0.0.5", 8080, &[ip("10.0.0.5")], &listed).is_ok());
        assert!(vet(Mode::Limited, "10.0.0.6", 8080, &[ip("10.0.0.6")], &listed).is_err());
    }

    #[test]
    fn disabled_mode_lets_only_loopback_through_even_for_a_listed_host() {
        let listed = [HostPort::new("nas.lan", 8080)];

        assert_eq!(
            vet(Mode::Disabled, "localhost", 8080, &[ip("127.0.0.1")], &[]),
            Ok(vec![sock("127.0.0.1", 8080)])
        );
        assert_eq!(
            vet(
                Mode::Disabled,
                "nas.lan",
                8080,
                &[ip("192.168.1.20")],
                &listed
            ),
            Err(DialDeny::Offline)
        );
        assert_eq!(
            vet(
                Mode::Disabled,
                "localhost",
                8080,
                &[ip("93.184.216.34")],
                &[]
            ),
            Err(DialDeny::Offline)
        );
    }

    #[test]
    fn full_mode_does_not_switch_the_address_check_off() {
        assert_eq!(
            vet(Mode::Full, "example.test", 443, &[ip("10.0.0.5")], &[]),
            Err(DialDeny::Private)
        );
    }

    #[test]
    fn the_second_resolution_cannot_replace_the_first() {
        let mut pins = Pins::new();
        let first = pins.pin(
            Mode::Limited,
            "example.test",
            443,
            &[ip("93.184.216.34")],
            &[],
        );
        let second = pins.pin(Mode::Limited, "example.test", 443, &[ip("10.0.0.5")], &[]);

        assert_eq!(first, Ok(vec![sock("93.184.216.34", 443)]));
        assert_eq!(second, first);
    }

    #[test]
    fn the_pin_is_per_host_and_port() {
        let mut pins = Pins::new();
        pins.pin(Mode::Limited, "a.test", 443, &[ip("93.184.216.34")], &[])
            .unwrap();

        assert_eq!(
            pins.pin(Mode::Limited, "b.test", 443, &[ip("10.0.0.5")], &[]),
            Err(DialDeny::Private)
        );
        assert_eq!(
            pins.pin(Mode::Limited, "a.test", 8443, &[ip("10.0.0.5")], &[]),
            Err(DialDeny::Private)
        );
    }

    #[test]
    fn a_refused_first_answer_is_not_pinned() {
        let mut pins = Pins::new();
        assert!(pins
            .pin(Mode::Limited, "example.test", 443, &[ip("10.0.0.5")], &[])
            .is_err());

        assert_eq!(
            pins.pin(
                Mode::Limited,
                "example.test",
                443,
                &[ip("93.184.216.34")],
                &[]
            ),
            Ok(vec![sock("93.184.216.34", 443)])
        );
    }

    #[test]
    fn two_spellings_of_one_host_share_a_pin() {
        let mut pins = Pins::new();
        let first = pins.pin(
            Mode::Limited,
            "Example.Test.",
            443,
            &[ip("93.184.216.34")],
            &[],
        );
        let second = pins.pin(Mode::Limited, "example.test", 443, &[ip("8.8.8.8")], &[]);

        assert_eq!(second, first);
    }

    #[test]
    fn a_pinned_answer_can_be_read_back_without_asking_again() {
        let mut pins = Pins::new();
        assert_eq!(pins.get("Example.Test.", 443), None);

        pins.pin(
            Mode::Limited,
            "example.test",
            443,
            &[ip("93.184.216.34")],
            &[],
        )
        .unwrap();

        assert_eq!(
            pins.get("EXAMPLE.test", 443),
            Some(vec![sock("93.184.216.34", 443)])
        );
        assert_eq!(
            pins.get("example.test", 80),
            None,
            "another port is another place"
        );
    }

    #[test]
    fn a_refused_answer_leaves_nothing_to_read_back() {
        let mut pins = Pins::new();

        let _ = pins.pin(Mode::Limited, "example.test", 443, &[ip("10.0.0.1")], &[]);

        assert_eq!(pins.get("example.test", 443), None);
    }

    #[test]
    fn a_host_that_is_not_a_host_is_refused() {
        assert_eq!(
            vet(Mode::Limited, "", 443, &[ip("93.184.216.34")], &[]),
            Err(DialDeny::NoAddress)
        );
    }
}
