//! `web_fetch`: read one page for the AI (DESIGN.md 4.9.14, 4.18.2, AC-113,
//! AC-117).
//!
//! Every connection goes through two checks. The caller's `Egress` is asked about
//! the name before anything is looked up; the addresses the name resolves to are
//! then judged by `serux-network` and the connection is pinned to them, so a
//! second lookup cannot move it (DNS rebinding). Redirects are followed only on
//! the same site, at most three times.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Url;
use serux_network::{is_loopback_host, DialDeny, HostPort, Mode, Pins};

use crate::fetch_body::{essence, to_text};
use crate::fetch_net::{request, request_via, Hop};
use crate::{Io, ProxyAddr, WebError};

/// Longest address worth asking for.
const MAX_URL_CHARS: usize = 2048;

/// Looks a name up. Synchronous, so a test can script the answers; the fetcher
/// calls it off the async threads.
pub trait Resolver: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> Vec<IpAddr>;
}

/// The operating system's resolver.
pub struct SystemResolver;

impl Resolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> Vec<IpAddr> {
        use std::net::ToSocketAddrs;
        (host, port)
            .to_socket_addrs()
            .map(|found| found.map(|a| a.ip()).collect())
            .unwrap_or_default()
    }
}

/// Limits of a fetch. The defaults are DESIGN.md 4.9.14: connect 5 s, 20 s in
/// all, 2 MiB read, three redirects.
#[derive(Debug, Clone, Copy)]
pub struct FetchOptions {
    pub connect_timeout: Duration,
    pub total_timeout: Duration,
    pub max_download: usize,
    pub max_redirects: usize,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(20),
            max_download: 2 * 1024 * 1024,
            max_redirects: 3,
        }
    }
}

/// A page, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchPage {
    /// Where it was read from, after same-site redirects.
    pub url: String,
    pub title: String,
    pub text: String,
    pub status: u16,
    /// The media type without parameters.
    pub content_type: String,
    /// The download hit the limit and was cut there.
    pub truncated: bool,
    /// How many bytes were read.
    pub bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    Page(FetchPage),
    /// The address redirects to another site. Nothing was sent there: the caller
    /// tells the model, which asks again, and the new site is asked about anew.
    Moved {
        url: String,
    },
}

pub struct Fetcher {
    mode: Mode,
    private_hosts: Vec<HostPort>,
    resolver: Arc<dyn Resolver>,
    options: FetchOptions,
    /// The user's proxy, if any (ADR-0052). Not used for loopback or listed hosts.
    proxy: Option<ProxyAddr>,
    /// Pages read in this turn, by normalized address. Memory only.
    cache: Mutex<HashMap<String, FetchPage>>,
}

impl Fetcher {
    pub fn new(
        mode: Mode,
        private_hosts: Vec<HostPort>,
        resolver: Arc<dyn Resolver>,
        options: FetchOptions,
    ) -> Self {
        Self {
            mode,
            private_hosts,
            resolver,
            options,
            proxy: None,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Reads pages through the user's proxy (ADR-0052). The name of a target is then not
    /// looked up on this machine; a loopback target and a `host:port` the person
    /// listed as private still go direct, with the usual check.
    pub fn with_proxy(mut self, proxy: Option<ProxyAddr>) -> Self {
        self.proxy = proxy;
        self
    }

    /// Whether a request for `address` goes through the proxy (for the audit).
    pub fn via_proxy(&self, address: &str) -> bool {
        let Ok(url) = parse_url(address) else {
            return false;
        };
        let port = url.port_or_known_default().unwrap_or(0);
        self.proxy_for(&host_of(&url), port).is_some()
    }

    fn proxy_for(&self, host: &str, port: u16) -> Option<&ProxyAddr> {
        let proxy = self.proxy.as_ref()?;
        let direct =
            is_loopback_host(host) || self.private_hosts.contains(&HostPort::new(host, port));
        (!direct).then_some(proxy)
    }

    /// A new turn starts with nothing remembered.
    pub fn new_turn(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }

    /// Two hosts are one site when they are the same or differ only by a leading
    /// `www.` (DESIGN.md 4.18.2).
    pub fn same_site(&self, a: &str, b: &str) -> bool {
        site_of(a) == site_of(b)
    }

    pub async fn fetch(&self, io: &Io<'_>, address: &str) -> Result<Fetched, WebError> {
        let start = parse_url(address)?;
        let key = start.as_str().to_owned();
        if let Some(page) = self.cached(&key) {
            return Ok(Fetched::Page(page));
        }
        let fetched = self.follow(io, start).await?;
        if let Fetched::Page(page) = &fetched {
            self.remember(key, page.clone());
        }
        Ok(fetched)
    }

    fn cached(&self, key: &str) -> Option<FetchPage> {
        self.cache.lock().ok()?.get(key).cloned()
    }

    fn remember(&self, key: String, page: FetchPage) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(key, page);
        }
    }

    /// The request and the same-site redirects after it.
    async fn follow(&self, io: &Io<'_>, start: Url) -> Result<Fetched, WebError> {
        // One lookup per name for the whole fetch: later requests reuse it.
        let mut pins = Pins::new();
        let mut current = start;
        // The first request and then at most `max_redirects` more. A redirect that
        // answers the last of them is "too many", below.
        for _ in 0..=self.options.max_redirects {
            match self.hop(io, &current, &mut pins).await? {
                Hop::Page {
                    status,
                    content_type,
                    bytes,
                    truncated,
                } => return page_of(&current, status, &content_type, &bytes, truncated),
                Hop::Redirect { location } => {
                    let next = target_of(&current, location.as_deref())?;
                    if !self.same_place(&current, &next) {
                        return Ok(Fetched::Moved {
                            url: next.to_string(),
                        });
                    }
                    current = next;
                }
            }
        }
        Err(WebError::BadResponse("too many redirects"))
    }

    fn same_place(&self, a: &Url, b: &Url) -> bool {
        a.scheme() == b.scheme()
            && a.port_or_known_default() == b.port_or_known_default()
            && self.same_site(&host_of(a), &host_of(b))
    }

    async fn hop(&self, io: &Io<'_>, url: &Url, pins: &mut Pins) -> Result<Hop, WebError> {
        let host = host_of(url);
        let port = url.port_or_known_default().ok_or(WebError::InvalidUrl)?;
        // First check, on the name, before anything is looked up.
        if !io.egress.allows(&host, port) {
            return Err(WebError::EgressDenied);
        }
        if let Some(proxy) = self.proxy_for(&host, port) {
            return self.hop_via(io, url, (&host, port), proxy, pins).await;
        }
        let addrs = self.pinned(&host, port, pins).await?;
        request(&self.options, url, &host, &addrs).await
    }

    async fn hop_via(
        &self,
        io: &Io<'_>,
        url: &Url,
        (host, port): (&str, u16),
        proxy: &ProxyAddr,
        pins: &mut Pins,
    ) -> Result<Hop, WebError> {
        // An address in the URL is judged here and not left to the proxy: a private
        // one is refused before anything is sent (ADR-0052 P5).
        if host.parse::<IpAddr>().is_ok() {
            self.pinned(host, port, pins).await?;
        }
        if !io.egress.allows_proxy(proxy.host(), proxy.port()) {
            return Err(WebError::EgressDenied);
        }
        request_via(&self.options, url, proxy).await
    }

    /// The addresses `host` may be connected to: looked up once, judged, kept.
    async fn pinned(
        &self,
        host: &str,
        port: u16,
        pins: &mut Pins,
    ) -> Result<Vec<SocketAddr>, WebError> {
        if let Some(known) = pins.get(host, port) {
            return Ok(known);
        }
        let resolved = match host.parse::<IpAddr>() {
            Ok(ip) => vec![ip],
            Err(_) => self.lookup(host, port).await,
        };
        let literal = host.parse::<IpAddr>().is_ok();
        pins.pin(self.mode, host, port, &resolved, &self.private_hosts)
            .map_err(|deny| match deny {
                DialDeny::NoAddress => WebError::Unreachable,
                // A name that came back non-public may be a proxy's fake-ip answer.
                DialDeny::Private if !literal => WebError::PrivateResolved,
                DialDeny::Private | DialDeny::Offline => WebError::PrivateAddress,
            })
    }

    async fn lookup(&self, host: &str, port: u16) -> Vec<IpAddr> {
        let resolver = Arc::clone(&self.resolver);
        let name = host.to_owned();
        tokio::task::spawn_blocking(move || resolver.resolve(&name, port))
            .await
            .unwrap_or_default()
    }
}

fn page_of(
    url: &Url,
    status: u16,
    content_type: &str,
    bytes: &[u8],
    truncated: bool,
) -> Result<Fetched, WebError> {
    let body = to_text(content_type, bytes, truncated)?;
    Ok(Fetched::Page(FetchPage {
        url: url.to_string(),
        title: body.title,
        text: body.text,
        status,
        content_type: essence(content_type),
        truncated,
        bytes: bytes.len(),
    }))
}

/// An address the model gave, made safe to ask for: plain `http` or `https`, a
/// host, no credentials, a real port, not absurdly long. The fragment and a dot
/// after the host are dropped, so spellings of one address are one address.
fn parse_url(address: &str) -> Result<Url, WebError> {
    if address.chars().count() > MAX_URL_CHARS {
        return Err(WebError::InvalidUrl);
    }
    let mut url = Url::parse(address.trim()).map_err(|_| WebError::InvalidUrl)?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port() != Some(0);
    if !plain {
        return Err(WebError::InvalidUrl);
    }
    url.set_fragment(None);
    if let Some(host) = url.host_str().filter(|h| h.ends_with('.')) {
        let trimmed = host.trim_end_matches('.').to_owned();
        url.set_host(Some(&trimmed))
            .map_err(|_| WebError::InvalidUrl)?;
    }
    Ok(url)
}

/// Where a redirect points, resolved against the address that answered.
fn target_of(from: &Url, location: Option<&str>) -> Result<Url, WebError> {
    let raw = location.map(str::trim).filter(|l| !l.is_empty());
    let raw = raw.ok_or(WebError::BadResponse("redirect without a target"))?;
    let next = from
        .join(raw)
        .map_err(|_| WebError::BadResponse("redirect without a usable target"))?;
    parse_url(next.as_str()).map_err(|_| WebError::BadResponse("redirect without a usable target"))
}

/// The host as the policy sees it: IPv6 without its URL brackets, no trailing dot.
fn host_of(url: &Url) -> String {
    url.host_str()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn site_of(host: &str) -> String {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}
