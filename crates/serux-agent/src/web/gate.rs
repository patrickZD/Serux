//! `WebGate` (DESIGN.md 4.9.14, AC-112, AC-116): may this web call go out, must
//! the person be asked first, or is it refused?
//!
//! A pure function. No I/O, no clock, and nothing from the model's text or from a
//! page decides here (RL-04): the input is the tool name, the target the model
//! asked for, the settings and what the person already answered.
//!
//! The private-address rule here is the first of two checks. It looks at the host
//! as written; `serux-network`'s dialer checks the addresses the name resolves to
//! before connecting (DESIGN.md 4.18.2). The ranges are the same in both.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// `<WEB_MAX_SEARCHES_PER_TURN>`.
pub const MAX_SEARCHES_PER_TURN: u32 = 6;
/// `<WEB_MAX_FETCHES_PER_TURN>`.
pub const MAX_FETCHES_PER_TURN: u32 = 8;
/// Longest address `web_fetch` takes, in characters.
pub const MAX_URL_CHARS: usize = 2048;

/// The call, as the model made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// `web_search` on the service the conversation uses.
    Search { provider: String },
    /// `web_fetch` of this address, unchanged.
    Fetch { url: String },
}

/// Whether the person agreed to use the search service, for this device or, with
/// no device, for this conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    NotAsked,
    Granted,
    Denied,
}

/// Everything the decision depends on.
#[derive(Debug, Clone)]
pub struct GateInput {
    pub call: Call,
    /// Ids of the enabled search services.
    pub enabled_providers: Vec<String>,
    /// `allowed_domains` from `search.toml`: lower case, no port, no wildcard.
    pub allowed_domains: Vec<String>,
    /// For a search: the consent for its service.
    pub consent: Consent,
    /// Domains the person allowed "this time" in this turn.
    pub allowed_this_turn: Vec<String>,
    /// Domains the person refused in this turn.
    pub denied_this_turn: Vec<String>,
    pub searches_used: u32,
    pub fetches_used: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskKind {
    /// "Use <service> to search the web?"
    FirstUse,
    /// "Read <domain>?"
    Domain { domain: String },
}

/// Why a call is refused. Each has a fixed text for the model and a localized
/// reason for the panel (DESIGN.md 4.9.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    Disabled,
    Invalid,
    Private,
    UserDenied,
    Quota,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask(AskKind),
    Deny(DenyReason),
}

pub fn decide(input: &GateInput) -> Verdict {
    match &input.call {
        Call::Search { provider } => decide_search(input, provider),
        Call::Fetch { url } => decide_fetch(input, url),
    }
}

fn decide_search(input: &GateInput, provider: &str) -> Verdict {
    if !input.enabled_providers.iter().any(|p| p == provider) {
        return Verdict::Deny(DenyReason::Disabled);
    }
    if input.searches_used >= MAX_SEARCHES_PER_TURN {
        return Verdict::Deny(DenyReason::Quota);
    }
    match input.consent {
        Consent::Granted => Verdict::Allow,
        Consent::NotAsked => Verdict::Ask(AskKind::FirstUse),
        Consent::Denied => Verdict::Deny(DenyReason::UserDenied),
    }
}

/// The order matters: an address that is not an address, or one on this machine
/// or the local network, is refused before anything else, and never asked about.
fn decide_fetch(input: &GateInput, url: &str) -> Verdict {
    let Some(host) = host_of(url) else {
        return Verdict::Deny(DenyReason::Invalid);
    };
    if is_private_host(&host) {
        return Verdict::Deny(DenyReason::Private);
    }
    if input.enabled_providers.is_empty() {
        return Verdict::Deny(DenyReason::Disabled);
    }
    if input.fetches_used >= MAX_FETCHES_PER_TURN {
        return Verdict::Deny(DenyReason::Quota);
    }
    let same = |d: &String| normalize_domain(d) == host;
    if input.denied_this_turn.iter().any(same) {
        return Verdict::Deny(DenyReason::UserDenied);
    }
    if input.allowed_domains.iter().any(same) || input.allowed_this_turn.iter().any(same) {
        return Verdict::Allow;
    }
    Verdict::Ask(AskKind::Domain { domain: host })
}

/// A domain as it is compared: trimmed, lower case, no trailing dot.
pub fn normalize_domain(domain: &str) -> String {
    domain.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// The host of a plain `http` or `https` address without a user name or a
/// password, normalized; `None` for anything else. Brackets around an IPv6
/// address are kept off.
pub fn host_of(url: &str) -> Option<String> {
    if url.chars().count() > MAX_URL_CHARS {
        return None;
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| {
            let (scheme, rest) = url.split_once("://")?;
            let plain = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
            plain.then_some(rest)
        })?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // A user name or a password is refused here by name. The character check
    // below would also catch the `@`, but this is the rule the design states, and
    // it must not depend on what a host may contain.
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = match authority.strip_prefix('[') {
        Some(inner) => inner.split_once(']')?.0,
        None => authority.rsplit_once(':').map_or(authority, |(h, port)| {
            if port.bytes().all(|b| b.is_ascii_digit()) {
                h
            } else {
                authority
            }
        }),
    };
    let host = normalize_domain(host);
    let ok = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'_'));
    ok.then_some(host)
}

/// This machine, the local network, link-local and unspecified addresses, and
/// IPv6 addresses that carry one of those.
fn is_private_host(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => private_v4(a),
        Ok(IpAddr::V6(a)) => private_v6(a),
        Err(_) => false,
    }
}

fn private_v4(a: Ipv4Addr) -> bool {
    a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified()
}

fn private_v6(a: Ipv6Addr) -> bool {
    if let Some(v4) = a.to_ipv4_mapped() {
        return private_v4(v4);
    }
    let first = a.segments()[0];
    a.is_loopback() || a.is_unspecified() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80
}
