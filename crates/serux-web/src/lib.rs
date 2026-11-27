//! Web search and page reading for the AI (DESIGN.md 4.10.4, 4.9.14, ADR-0044).
//!
//! This crate decides nothing about permission and writes no audit: the caller
//! (`serux-agent`) gates the call, and the app supplies the [`Egress`] check
//! built on `serux-network::check`. It depends on neither `serux-agent` nor
//! `serux-llm`, so the small traits below live here.

mod brave;
mod deepseek;
mod fetch;
mod fetch_body;
mod fetch_net;
mod html;
mod html_text;
mod http;
mod page;
mod proxy;
mod search;
mod searxng;

use std::fmt;

pub use fetch::{FetchOptions, FetchPage, Fetched, Fetcher, Resolver, SystemResolver};
pub use html_text::{html_to_text, PageText, MAX_DEPTH};
pub use http::Options;
pub use page::{cut_from, wrap_web_page, Part};
pub use proxy::ProxyAddr;
pub use search::{
    KeyedConfig, Lang, Recency, SearchHit, SearchQuery, SearchResults, SearchService,
    SearxngConfig, WEB_SEARCH_RESULT_BYTES,
};

/// Timeouts for tests and tools: the retry wait and the total timeout, in
/// milliseconds. Production code uses `SearchService::searxng`, whose defaults
/// are the DESIGN.md 4.9.14 values.
pub fn http_options(retry_backoff: std::time::Duration, total_timeout_ms: u64) -> Options {
    Options {
        retry_backoff,
        total_timeout: std::time::Duration::from_millis(total_timeout_ms),
        ..Options::default()
    }
}

/// Network policy gate, implemented by the app with `serux-network::check`.
pub trait Egress: Send + Sync {
    /// `true` when a connection to `host:port` for a web search is allowed.
    fn allows(&self, host: &str, port: u16) -> bool;

    /// `true` when a connection to the user's proxy at `host:port` is allowed.
    /// Asked once per request that goes through it, next to [`Egress::allows`]
    /// for the target (ADR-0052 P4). Refuses unless the app says otherwise.
    fn allows_proxy(&self, _host: &str, _port: u16) -> bool {
        false
    }
}

/// Supplies the service key per request. A key is never stored in an adapter.
pub trait KeyProvider: Send + Sync {
    fn key(&self, key_ref: &str) -> Option<SecretKey>;
}

/// What a call needs from the app.
pub struct Io<'a> {
    pub egress: &'a dyn Egress,
    pub keys: &'a dyn KeyProvider,
}

/// A key held for one request. `Debug` hides it; the buffer is overwritten on
/// drop (best effort without `unsafe`, `black_box` keeps the write from being
/// elided).
pub struct SecretKey(Vec<u8>);

impl SecretKey {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// Why a web call failed. Fixed text only: no target, query or response body,
/// so it is safe in any log and in a tool result (DESIGN.md 4.9.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebError {
    /// The egress check refused the target. No connection was made.
    EgressDenied,
    /// 401 or 403, or a key the service needs could not be read. Not retried.
    Auth,
    /// 429 or 5xx, still failing after the one retry.
    RateLimited {
        retry_after_s: Option<u64>,
    },
    Timeout,
    /// Connection failed or dropped.
    Unreachable,
    /// The service answered with something that is not a search result.
    BadResponse(&'static str),
    /// The service settings are not usable.
    BadConfig(&'static str),
    /// Not an address that can be read: not `http` or `https`, user and password in
    /// it, no host, port 0, or too long.
    InvalidUrl,
    /// The name resolves to this machine, the local network or a reserved address,
    /// and the user did not list that host and port.
    PrivateAddress,
    /// A name that was looked up on this machine and came back as a loopback,
    /// private, link-local or reserved address (AC-175). Only without a proxy: a
    /// proxy's fake-ip mode answers every name this way, so the person is asked
    /// whether one is running instead of being told the page is private.
    PrivateResolved,
    /// A content type or encoding that is not read.
    Unsupported(&'static str),
    /// The site answered with this status. Not retried.
    HttpStatus(u16),
}

impl fmt::Display for WebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WebError::EgressDenied => f.write_str("network policy refused the target"),
            WebError::Auth => f.write_str("the search service refused the key"),
            WebError::RateLimited { .. } => f.write_str("the search service is busy"),
            WebError::Timeout => f.write_str("the search service did not answer in time"),
            WebError::Unreachable => f.write_str("the search service could not be reached"),
            WebError::BadResponse(why) => write!(f, "unexpected search response: {why}"),
            WebError::BadConfig(why) => write!(f, "bad search service settings: {why}"),
            WebError::InvalidUrl => f.write_str("not an address that can be read"),
            WebError::PrivateAddress => {
                f.write_str("the address is on this machine or a private network")
            }
            WebError::PrivateResolved => {
                f.write_str("the name resolved to this machine or a private network")
            }
            WebError::Unsupported(what) => write!(f, "unsupported {what}"),
            WebError::HttpStatus(code) => write!(f, "the site answered {code}"),
        }
    }
}

impl std::error::Error for WebError {}
