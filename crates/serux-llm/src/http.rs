//! The single egress point for model requests (DESIGN.md section 4.10.3).
//!
//! Every model request goes through [`HttpTransport::post_sse`]: egress check
//! first, no redirects, no system proxy, key fetched per request, bounded
//! retries. Response and request bodies are never logged or put in an error.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Once;
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Client, Proxy, Response, StatusCode, Url};

use crate::{Io, LlmError, SecretKey};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A server-sent `retry-after` longer than this is not waited for.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);

static INSTALL_PROVIDER: Once = Once::new();

/// How one endpoint is reached.
#[derive(Debug, Clone, Default)]
pub struct TransportOptions {
    /// `http://host:port` CONNECT proxy; `None` means direct.
    pub proxy: Option<String>,
    /// `network.enabled = disabled`: the target host name is pinned to loopback.
    pub loopback_only: bool,
    pub max_retries: u32,
    pub backoff_base: Duration,
}

#[derive(Debug, Clone)]
pub struct HttpTransport {
    client: Client,
    /// `(host, port)` of the proxy, checked next to the target.
    proxy: Option<(String, u16)>,
    max_retries: u32,
    backoff_base: Duration,
}

impl HttpTransport {
    /// Builds the client for one endpoint. `target` is its `base_url`.
    pub fn new(target: &Url, options: &TransportOptions) -> Result<Self, LlmError> {
        // reqwest is built with `rustls-no-provider`: without a process-wide
        // provider the first TLS use panics. An error here only means another
        // provider was installed first, which is fine.
        INSTALL_PROVIDER.call_once(|| {
            let _ = rustls::crypto::ring::default_provider().install_default();
        });
        let mut builder = Client::builder()
            // A redirect would carry the request to a host that was never checked.
            .redirect(reqwest::redirect::Policy::none())
            // Never read HTTP_PROXY or the system proxy; endpoints name their own.
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT);
        if options.loopback_only {
            if let Some(host) = target.host_str().filter(|h| h.parse::<IpAddr>().is_err()) {
                let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
                builder = builder.resolve(host, loopback);
            }
        }
        let proxy = match &options.proxy {
            Some(raw) => Some(proxy_target(raw)?),
            None => None,
        };
        if let Some(raw) = &options.proxy {
            let proxy = Proxy::all(raw).map_err(|_| LlmError::Protocol("bad proxy address"))?;
            builder = builder.proxy(proxy);
        }
        let client = builder
            .build()
            .map_err(|_| LlmError::Protocol("http client could not be built"))?;
        Ok(Self {
            client,
            proxy,
            max_retries: options.max_retries,
            backoff_base: options.backoff_base,
        })
    }
}

fn proxy_target(raw: &str) -> Result<(String, u16), LlmError> {
    let url = Url::parse(raw).map_err(|_| LlmError::Protocol("bad proxy address"))?;
    let host = url
        .host_str()
        .ok_or(LlmError::Protocol("bad proxy address"))?;
    let port = url
        .port_or_known_default()
        .ok_or(LlmError::Protocol("bad proxy address"))?;
    Ok((host.to_owned(), port))
}

/// What an adapter needs to reach one endpoint.
pub(crate) struct EndpointSettings<'a> {
    pub base_url: &'a str,
    pub proxy: Option<&'a str>,
    pub loopback_only: bool,
    pub max_retries: u32,
    pub backoff_base: Duration,
}

/// Validates the endpoint settings (DESIGN.md section 4.10.3) and builds the
/// connection pool for it. Returns the checked base URL with the transport.
pub(crate) fn open_endpoint(s: &EndpointSettings<'_>) -> Result<(Url, HttpTransport), LlmError> {
    let base = validate_base_url(s.base_url)?;
    if s.loopback_only {
        let proxy_ok = match s.proxy {
            Some(raw) => Url::parse(raw).map(|u| is_loopback(&u)).unwrap_or(false),
            None => true,
        };
        if !proxy_ok {
            return Err(LlmError::Protocol(
                "proxy must be loopback when network is disabled",
            ));
        }
    }
    let options = TransportOptions {
        proxy: s.proxy.map(str::to_owned),
        loopback_only: s.loopback_only,
        max_retries: s.max_retries,
        backoff_base: s.backoff_base,
    };
    let transport = HttpTransport::new(&base, &options)?;
    Ok((base, transport))
}

/// `https://`, or `http://` for a loopback host only; no query, fragment or
/// user info (DESIGN.md section 4.10.3).
fn validate_base_url(raw: &str) -> Result<Url, LlmError> {
    let url = Url::parse(raw).map_err(|_| LlmError::Protocol("bad base url"))?;
    let clean = url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some();
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url));
    if clean && scheme_ok {
        Ok(url)
    } else {
        Err(LlmError::Protocol(
            "base url must be https, or http on loopback",
        ))
    }
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

/// How the endpoint key is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyHeader {
    /// `x-api-key: <key>` (Anthropic).
    XApiKey,
    /// `authorization: Bearer <key>` (OpenAI-compatible).
    Bearer,
}

/// One request. The key is fetched inside, for each attempt (ADR-0043 D-P).
pub(crate) struct Post<'a> {
    pub url: &'a Url,
    pub headers: &'a [(&'static str, String)],
    pub key_ref: Option<&'a str>,
    pub key_header: KeyHeader,
    pub body: &'a [u8],
}

enum Failure {
    Final(LlmError),
    Retry {
        error: LlmError,
        wait: Option<Duration>,
    },
}

impl From<LlmError> for Failure {
    fn from(error: LlmError) -> Self {
        Self::Final(error)
    }
}

impl Failure {
    fn retry(error: LlmError) -> Self {
        Self::Retry { error, wait: None }
    }
}

impl HttpTransport {
    /// POSTs and returns the response once its status is a success. Network
    /// errors, 429 and 5xx are retried up to `max_retries` times; 4xx and
    /// redirects are not.
    pub(crate) async fn post_sse(
        &self,
        io: &Io<'_>,
        post: &Post<'_>,
    ) -> Result<Response, LlmError> {
        let mut attempt = 0;
        loop {
            let (error, wait) = match self.try_once(io, post).await {
                Ok(response) => return Ok(response),
                Err(Failure::Final(error)) => return Err(error),
                Err(Failure::Retry { error, wait }) => (error, wait),
            };
            if attempt >= self.max_retries {
                return Err(error);
            }
            let wait = wait
                .unwrap_or_else(|| self.backoff(attempt))
                .min(MAX_RETRY_WAIT);
            tokio::time::sleep(wait).await;
            attempt += 1;
        }
    }

    async fn try_once(&self, io: &Io<'_>, post: &Post<'_>) -> Result<Response, Failure> {
        self.check_egress(io, post.url)?;
        let request = self.build(io, post)?;
        let sent = tokio::time::timeout(io.idle_timeout, request.send()).await;
        match sent {
            Err(_) => Err(Failure::retry(LlmError::Timeout)),
            Ok(Err(_)) => Err(Failure::retry(LlmError::Network)),
            Ok(Ok(response)) => classify(response),
        }
    }

    /// The target and, when set, the proxy must both pass (section 4.10.3).
    fn check_egress(&self, io: &Io<'_>, url: &Url) -> Result<(), LlmError> {
        let port = url
            .port_or_known_default()
            .ok_or(LlmError::Protocol("url without a port"))?;
        if !io.egress.allows(&host_string(url), port) {
            return Err(LlmError::EgressDenied);
        }
        if let Some((host, port)) = &self.proxy {
            if !io.egress.allows(host, *port) {
                return Err(LlmError::EgressDenied);
            }
        }
        Ok(())
    }

    fn build(&self, io: &Io<'_>, post: &Post<'_>) -> Result<reqwest::RequestBuilder, LlmError> {
        let mut request = self.client.post(post.url.clone()).body(post.body.to_vec());
        for (name, value) in post.headers {
            let value =
                HeaderValue::from_str(value).map_err(|_| LlmError::Protocol("bad header"))?;
            request = request.header(HeaderName::from_static(name), value);
        }
        if let Some(key_ref) = post.key_ref {
            // No key means no request: an unauthenticated call would only fail later.
            let key = io.keys.key(key_ref).ok_or(LlmError::Auth)?;
            let (name, bytes) = match post.key_header {
                KeyHeader::XApiKey => ("x-api-key", key.expose().to_vec()),
                KeyHeader::Bearer => ("authorization", [b"Bearer ", key.expose()].concat()),
            };
            // The header bytes are a second copy of the key: wipe it too.
            let copy = SecretKey::new(bytes);
            let mut value = HeaderValue::from_bytes(copy.expose())
                .map_err(|_| LlmError::Protocol("bad key"))?;
            value.set_sensitive(true);
            request = request.header(HeaderName::from_static(name), value);
            // `key` and `copy` are wiped when they drop here.
        }
        Ok(request)
    }

    fn backoff(&self, attempt: u32) -> Duration {
        self.backoff_base
            .saturating_mul(2u32.saturating_pow(attempt))
    }
}

/// The host as the egress policy sees it: IPv6 without its URL brackets.
fn host_string(url: &Url) -> String {
    url.host_str()
        .map(|h| h.trim_start_matches('[').trim_end_matches(']').to_owned())
        .unwrap_or_default()
}

fn classify(response: Response) -> Result<Response, Failure> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status.is_redirection() {
        return Err(LlmError::Protocol("redirect refused").into());
    }
    let wait = retry_after(&response);
    // The body is dropped unread: it may echo request content.
    Err(match status {
        StatusCode::TOO_MANY_REQUESTS => Failure::Retry {
            error: LlmError::RateLimited {
                retry_after_s: wait.map(|w| w.as_secs()),
            },
            wait,
        },
        s if s.is_server_error() => Failure::retry(LlmError::Server(s.as_u16())),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => LlmError::Auth.into(),
        StatusCode::NOT_FOUND => LlmError::NotFound.into(),
        _ => LlmError::InvalidRequest.into(),
    })
}

fn retry_after(response: &Response) -> Option<Duration> {
    let value = response.headers().get("retry-after")?.to_str().ok()?;
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn local_transport() -> HttpTransport {
        let url = Url::parse("http://127.0.0.1/").expect("url");
        HttpTransport::new(&url, &TransportOptions::default()).expect("transport")
    }

    impl HttpTransport {
        async fn probe_status(&self, url: &str) -> Result<u16, LlmError> {
            let response = self
                .client
                .get(url)
                .send()
                .await
                .map_err(|_| LlmError::Network)?;
            Ok(response.status().as_u16())
        }
    }

    /// Proves the `ring` provider is installed: without it, building the TLS
    /// client or sending a request panics (reqwest `rustls-no-provider`).
    #[test]
    fn transport_sends_a_request_to_loopback_without_panicking() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let port = listener.local_addr().expect("addr").port();
            tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                    )
                    .await;
            });
            let transport = local_transport();
            let status = transport
                .probe_status(&format!("http://127.0.0.1:{port}/"))
                .await
                .expect("request");
            assert_eq!(status, 200);
        });
    }

    #[test]
    fn transport_does_not_follow_redirects() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let port = listener.local_addr().expect("addr").port();
            tokio::spawn(async move {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                    )
                    .await;
            });
            let transport = local_transport();
            let status = transport
                .probe_status(&format!("http://127.0.0.1:{port}/"))
                .await
                .expect("request");
            assert_eq!(status, 302);
        });
    }
}
