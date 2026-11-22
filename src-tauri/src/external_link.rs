//! Opening a link in the system browser (DESIGN.md 4.9.15, ADR-0047, RL-13, RL-15).
//!
//! The UI checks a URL for a good message; this check is the authority.
//! Serux makes no request itself: the default browser does, after the person's click.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Longest URL accepted, in bytes.
pub const MAX_URL_LEN: usize = 2048;

/// Why a URL is not opened. The text is for logs; the UI shows the link as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkError {
    TooLong,
    BadCharacter,
    Scheme,
    Userinfo,
    BadHost,
    InternalAddress,
    BadPort,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::TooLong => "the link is longer than 2048 bytes",
            Self::BadCharacter => "the link has a space, control or non-ASCII character",
            Self::Scheme => "only http and https links open",
            Self::Userinfo => "a link with a user name or password does not open",
            Self::BadHost => "the link has no usable host name",
            Self::InternalAddress => "a link to a local or private address does not open",
            Self::BadPort => "the link has an invalid port",
        };
        f.write_str(text)
    }
}

impl std::error::Error for LinkError {}

/// The URL when it may be opened. The scheme is matched without regard to case.
pub fn validate(url: &str) -> Result<&str, LinkError> {
    if url.len() > MAX_URL_LEN {
        return Err(LinkError::TooLong);
    }
    if !url.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(LinkError::BadCharacter);
    }
    let rest = strip_scheme(url).ok_or(LinkError::Scheme)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = rest.get(..end).unwrap_or_default();
    // Browsers read a backslash as a slash, so it is checked before the `@`.
    if authority.contains('\\') {
        return Err(LinkError::BadHost);
    }
    if authority.contains('@') {
        return Err(LinkError::Userinfo);
    }
    let (host, port) = split_port(authority)?;
    if let Some(port) = port {
        check_port(port)?;
    }
    check_host(host)?;
    Ok(url)
}

fn strip_scheme(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")).then_some(rest)
}

/// Split `host:port`; an IPv6 literal keeps its brackets and may contain colons.
fn split_port(authority: &str) -> Result<(&str, Option<&str>), LinkError> {
    if authority.starts_with('[') {
        let close = authority.find(']').ok_or(LinkError::BadHost)?;
        let host = authority.get(..=close).ok_or(LinkError::BadHost)?;
        return match authority.get(close + 1..).unwrap_or_default() {
            "" => Ok((host, None)),
            tail => tail
                .strip_prefix(':')
                .map(|p| (host, Some(p)))
                .ok_or(LinkError::BadHost),
        };
    }
    Ok(match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    })
}

fn check_port(port: &str) -> Result<(), LinkError> {
    // An empty port (`host:`) is legal and means the default.
    if port.is_empty() {
        return Ok(());
    }
    let digits = port.bytes().all(|b| b.is_ascii_digit());
    if digits && port.len() <= 5 && port.parse::<u32>().is_ok_and(|n| n <= 65535) {
        Ok(())
    } else {
        Err(LinkError::BadPort)
    }
}

fn check_host(host: &str) -> Result<(), LinkError> {
    if host.is_empty() {
        return Err(LinkError::BadHost);
    }
    if let Some(inner) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        let ip: Ipv6Addr = inner.parse().map_err(|_| LinkError::BadHost)?;
        return reject_internal(IpAddr::V6(ip));
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    let lower = name.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
        return Err(LinkError::InternalAddress);
    }
    if !lower.split('.').all(valid_label) {
        return Err(LinkError::BadHost);
    }
    // A last label that starts with a digit is an address in some spelling
    // (`127.1`, `0x7f.1`, `2130706433`). Only the plain dotted quad is
    // understood here; anything else is refused instead of guessed.
    let last = lower.rsplit('.').next().unwrap_or_default();
    if last.starts_with(|c: char| c.is_ascii_digit()) {
        let ip: Ipv4Addr = lower.parse().map_err(|_| LinkError::BadHost)?;
        return reject_internal(IpAddr::V4(ip));
    }
    Ok(())
}

fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn reject_internal(ip: IpAddr) -> Result<(), LinkError> {
    if is_internal(ip) {
        Err(LinkError::InternalAddress)
    } else {
        Ok(())
    }
}

fn is_internal(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.octets()[0] == 0
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_internal(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                // fc00::/7 unique local, fe80::/10 link local.
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80
        }
    }
}

/// Validate, then hand the URL to `opener`. A refused URL never reaches it.
pub fn open_checked<F>(url: &str, opener: F) -> Result<(), String>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    let url = validate(url).map_err(|e| e.to_string())?;
    opener(url)
}

/// Open `url` in the system default browser, after the UI's click (DESIGN.md 4.9.15).
#[tauri::command]
pub fn open_external_url(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    open_checked(&url, |checked| {
        app.opener()
            .open_url(checked, None::<&str>)
            .map_err(|e| e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_web_links() {
        for url in [
            "https://example.com",
            "https://example.com/a/b?q=1#frag",
            "http://example.com:8080/x",
            "HTTP://EXAMPLE.COM",
            "HtTpS://Example.Com/Path",
            "https://sub.example.co.uk./",
            "https://xn--mnchen-3ya.de/",
            "https://93.184.216.34/",
            "https://[2606:2800:220:1::1]/",
            "https://example.com:/",
        ] {
            assert_eq!(validate(url), Ok(url), "{url}");
        }
    }

    #[test]
    fn refuses_other_schemes() {
        for url in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "data:text/html,<b>x</b>",
            "file:///C:/Windows/win.ini",
            "ms-settings:network",
            "ftp://example.com/",
            "mailto:a@example.com",
            "//example.com/",
            "example.com",
            "https:example.com",
            "",
        ] {
            assert_eq!(validate(url), Err(LinkError::Scheme), "{url}");
        }
    }

    #[test]
    fn refuses_userinfo() {
        for url in [
            "https://user:pass@example.com/",
            "https://user@example.com/",
            "https://example.com@evil.test/",
            "https://@example.com/",
        ] {
            assert_eq!(validate(url), Err(LinkError::Userinfo), "{url}");
        }
        // An @ after the authority belongs to the path and is fine.
        assert!(validate("https://example.com/a@b").is_ok());
    }

    #[test]
    fn refuses_internal_addresses() {
        for url in [
            "http://127.0.0.1",
            "http://127.0.0.1:3000/x",
            "http://10.1.2.3/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[::]/",
            "http://[fe80::1]/",
            "http://[fd12:3456::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:192.168.0.1]/",
            "http://localhost/",
            "http://LOCALHOST:8080/",
            "http://localhost./",
            "http://app.localhost/",
        ] {
            assert_eq!(validate(url), Err(LinkError::InternalAddress), "{url}");
        }
    }

    #[test]
    fn address_ranges_stop_at_their_edges() {
        for url in [
            "http://172.15.0.1/",
            "http://172.32.0.1/",
            "http://192.167.1.1/",
            "http://11.0.0.1/",
            "http://[2001:db8::1]/",
        ] {
            assert!(validate(url).is_ok(), "{url}");
        }
    }

    #[test]
    fn refuses_odd_spellings_of_an_address() {
        for url in [
            "http://2130706433/",
            "http://0x7f.0.0.1/",
            "http://127.1/",
            "http://0177.0.0.1/",
            "http://1.2.3/",
            "http://[::1/",
            "http://[zz]/",
        ] {
            assert_eq!(validate(url), Err(LinkError::BadHost), "{url}");
        }
    }

    #[test]
    fn refuses_non_ascii_hosts_and_whitespace() {
        // The UI passes the punycode form; an IDN host in Unicode is refused here.
        for url in [
            "https://münchen.de/",
            " https://example.com/",
            "https://example.com/ ",
            "https://exa mple.com/",
            "https://example.com/\n",
            "https://example.com/\t",
            "https://example.com/\u{0}",
            "https://example.com/\u{202e}x",
        ] {
            assert_eq!(validate(url), Err(LinkError::BadCharacter), "{url:?}");
        }
    }

    #[test]
    fn refuses_bad_hosts_and_ports() {
        for url in [
            "https:///path",
            "https://",
            "https://.example.com/",
            "https://exa..mple.com/",
            "https://-a.example.com/",
            "https://exa_mple.com/",
            "https://example.com\\@evil.test/",
            "https://[::1]x/",
        ] {
            assert_eq!(validate(url), Err(LinkError::BadHost), "{url}");
        }
        for url in [
            "https://example.com:99999/",
            "https://example.com:65536/",
            "https://example.com:80a/",
            "https://example.com:-1/",
        ] {
            assert_eq!(validate(url), Err(LinkError::BadPort), "{url}");
        }
        assert!(validate("https://example.com:65535/").is_ok());
    }

    #[test]
    fn caps_the_length_at_2048() {
        let prefix = "https://example.com/";
        let at_limit = format!("{prefix}{}", "a".repeat(MAX_URL_LEN - prefix.len()));
        assert_eq!(at_limit.len(), MAX_URL_LEN);
        assert!(validate(&at_limit).is_ok());
        let over = format!("{at_limit}a");
        assert_eq!(validate(&over), Err(LinkError::TooLong));
    }

    #[test]
    fn a_refused_url_never_reaches_the_opener() {
        let mut calls = Vec::new();
        let refused = open_checked("javascript:alert(1)", |u| {
            calls.push(u.to_owned());
            Ok(())
        });
        assert!(refused.is_err());
        assert!(calls.is_empty());
        let opened = open_checked("https://example.com/a", |u| {
            calls.push(u.to_owned());
            Ok(())
        });
        assert!(opened.is_ok());
        assert_eq!(calls, ["https://example.com/a"]);
    }

    #[test]
    fn an_opener_failure_is_reported() {
        let result = open_checked("https://example.com/", |_| Err("no browser".into()));
        assert_eq!(result, Err("no browser".to_owned()));
    }
}
