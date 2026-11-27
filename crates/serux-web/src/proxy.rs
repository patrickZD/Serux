//! The HTTP proxy of the web tools (ADR-0052, DESIGN.md 4.10.4).
//!
//! Only `http://host:port`: a CONNECT proxy without authentication. The same rule
//! as the endpoints' `proxy` (DESIGN.md 4.10.3), so a value that `search.toml`
//! accepts is accepted here and the other way round.

use reqwest::Url;

use crate::WebError;

/// A proxy address that has been checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyAddr {
    url: String,
    host: String,
    port: u16,
}

impl ProxyAddr {
    pub fn parse(raw: &str) -> Result<Self, WebError> {
        let bad = || WebError::BadConfig("proxy must look like http://host:port");
        let rest = raw.strip_prefix("http://").ok_or_else(bad)?;
        if rest.contains(['/', '?', '#', '@']) {
            return Err(bad());
        }
        let url = Url::parse(raw).map_err(|_| bad())?;
        let host = url.host_str().filter(|h| !h.is_empty()).ok_or_else(bad)?;
        // `Url` drops a default port, so the text is what says a port was given.
        let port = rest
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or_else(bad)?;
        Ok(Self {
            host: host
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_owned(),
            url: raw.to_owned(),
            port,
        })
    }

    /// The host as the egress check reads it: no brackets around an IPv6 address.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn url(&self) -> &str {
        &self.url
    }
}
