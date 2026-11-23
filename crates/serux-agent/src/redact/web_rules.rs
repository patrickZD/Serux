//! Matchers of the web tier (DESIGN.md 4.11): private addresses, MAC addresses and
//! the device's own names. Structural only, like the others: no entropy.
//!
//! They work on bytes, and every span starts and ends on an ASCII byte, so a span
//! is always on a character boundary of the original text.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// A stretch of the text to replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Hit {
    pub start: usize,
    pub end: usize,
}

fn is_addr_byte(b: u8) -> bool {
    b.is_ascii_hexdigit() || matches!(b, b'.' | b':')
}

/// Runs of address-looking bytes: digits, hex letters, dots and colons.
fn runs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() && !is_addr_byte(bytes[at]) {
            at += 1;
        }
        if at >= bytes.len() {
            return None;
        }
        let start = at;
        while at < bytes.len() && is_addr_byte(bytes[at]) {
            at += 1;
        }
        Some((start, &text[start..at]))
    })
}

/// An IPv4 address in the private ranges (RFC 1918) or link-local.
fn private_v4(a: Ipv4Addr) -> bool {
    a.is_private() || a.is_link_local()
}

/// An IPv6 address in `fc00::/7` or `fe80::/10`, or one that carries a private
/// IPv4 address.
fn private_v6(a: Ipv6Addr) -> bool {
    if let Some(v4) = a.to_ipv4_mapped() {
        return private_v4(v4);
    }
    let first = a.segments()[0];
    first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
}

/// A word edge: the bytes next to a run must not continue a longer token. A dot
/// or colon trailing a run ("see 10.0.0.1.") is punctuation, not part of it.
fn trim_run(run: &str) -> &str {
    run.trim_end_matches(['.', ':'])
}

/// `10.0.0.1:8080` is an address and a port: the port is not part of the address.
fn without_port(run: &str) -> &str {
    match run.split_once(':') {
        Some((host, port))
            if host.parse::<Ipv4Addr>().is_ok() && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            host
        }
        _ => run,
    }
}

pub(super) fn find_private_ips(text: &str) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (start, run) in runs(text) {
        let run = without_port(trim_run(run));
        let parsed = run.trim_start_matches(':');
        let lead = run.len() - parsed.len();
        // `::1` keeps its colons; only an IPv4 run drops a leading colon.
        let (value, offset) = if run.parse::<Ipv6Addr>().is_ok() {
            (run, 0)
        } else {
            (parsed, lead)
        };
        let private = match value.parse::<IpAddr>() {
            Ok(IpAddr::V4(a)) => private_v4(a),
            Ok(IpAddr::V6(a)) => private_v6(a),
            Err(_) => false,
        };
        if private {
            hits.push(Hit {
                start: start + offset,
                end: start + offset + value.len(),
            });
        }
    }
    hits
}

/// Six pairs of hex digits separated by `:` or `-` (one kind throughout), or the
/// three groups of four with dots.
pub(super) fn find_macs(text: &str) -> Vec<Hit> {
    let bytes = text.as_bytes();
    let mut hits = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        match mac_at(bytes, at) {
            Some(len) => {
                hits.push(Hit {
                    start: at,
                    end: at + len,
                });
                at += len;
            }
            None => at += 1,
        }
    }
    hits
}

/// Whether a MAC address may start at `at`: the byte before is not part of a longer
/// token. A separator right after a letter or digit means this is the middle of one
/// (`aa:bb:cc:dd:ee:ff:00` has a second, shorter MAC inside it that is not one).
fn is_left_edge(bytes: &[u8], at: usize) -> bool {
    match at.checked_sub(1).map(|i| bytes[i]) {
        None => true,
        Some(b) if b.is_ascii_alphanumeric() => false,
        Some(b':' | b'-' | b'.') => at < 2 || !bytes[at - 2].is_ascii_alphanumeric(),
        Some(_) => true,
    }
}

/// Whether a MAC address may end at `at`: the next byte does not carry the group
/// on. `aa:bb:cc:dd:ee:ff:00` is seven groups, not a MAC with a tail; a sentence
/// ending in a dot or a colon is still a clean end.
fn is_edge(bytes: &[u8], at: usize) -> bool {
    match bytes.get(at) {
        None => true,
        Some(b) if b.is_ascii_alphanumeric() => false,
        Some(b':' | b'-' | b'.') => bytes
            .get(at + 1)
            .is_none_or(|next| !next.is_ascii_alphanumeric()),
        Some(_) => true,
    }
}

/// The length of a MAC address starting at `at`, if there is one that begins and
/// ends on a clean edge.
fn mac_at(bytes: &[u8], at: usize) -> Option<usize> {
    if !is_left_edge(bytes, at) {
        return None;
    }
    let len = pairs_mac(bytes, at).or_else(|| dotted_mac(bytes, at))?;
    is_edge(bytes, at + len).then_some(len)
}

/// `aa:bb:cc:dd:ee:ff` or `aa-bb-cc-dd-ee-ff`.
fn pairs_mac(bytes: &[u8], at: usize) -> Option<usize> {
    let sep = *bytes.get(at + 2)?;
    if sep != b':' && sep != b'-' {
        return None;
    }
    for pair in 0..6 {
        let p = at + pair * 3;
        let (a, b) = (*bytes.get(p)?, *bytes.get(p + 1)?);
        if !a.is_ascii_hexdigit() || !b.is_ascii_hexdigit() {
            return None;
        }
        if pair < 5 && bytes.get(p + 2) != Some(&sep) {
            return None;
        }
    }
    Some(17)
}

/// `aabb.ccdd.eeff`.
fn dotted_mac(bytes: &[u8], at: usize) -> Option<usize> {
    for group in 0..3 {
        let p = at + group * 5;
        for k in 0..4 {
            if !bytes.get(p + k)?.is_ascii_hexdigit() {
                return None;
            }
        }
        if group < 2 && bytes.get(p + 4) != Some(&b'.') {
            return None;
        }
    }
    Some(14)
}

/// Every place `needle` appears in `text`, ignoring ASCII letter case, where the
/// bytes on both sides do not continue a longer name. Used for the device's host
/// name and serial number.
pub(super) fn find_names(text: &str, needle: &str) -> Vec<Hit> {
    let hay = text.as_bytes();
    let want = needle.as_bytes();
    let mut hits = Vec::new();
    if want.is_empty() || want.len() > hay.len() {
        return hits;
    }
    let part_of_name = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    for start in 0..=hay.len() - want.len() {
        let end = start + want.len();
        if !hay[start..end].eq_ignore_ascii_case(want) {
            continue;
        }
        let before = start.checked_sub(1).map(|i| hay[i]);
        let after = hay.get(end).copied();
        if before.is_none_or(|b| !part_of_name(b)) && after.is_none_or(|b| !part_of_name(b)) {
            hits.push(Hit { start, end });
        }
    }
    hits
}
