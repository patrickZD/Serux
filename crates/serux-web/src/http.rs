//! The one place a search request leaves this crate (DESIGN.md 4.10.4, 4.18.2).
//!
//! Egress check first, no redirects, no system proxy, key fetched for each
//! attempt, one retry for 429 and 5xx. Bodies and headers are never put in an
//! error.

use std::sync::Once;
use std::time::Duration;

use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Client, Proxy, Response, StatusCode, Url};

use crate::{Io, ProxyAddr, SecretKey, WebError};

static INSTALL_PROVIDER: Once = Once::new();

/// reqwest is built with `rustls-no-provider`: without a process-wide provider the
/// first TLS use panics. An error here only means another provider was installed
/// first, which is fine.
pub(crate) fn ensure_crypto_provider() {
    INSTALL_PROVIDER.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// A server-sent `retry-after` longer than this is not waited for.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(10);

/// Timeouts and the retry wait. The defaults are DESIGN.md 4.9.14: connect 5 s,
/// 20 s in all, and one retry.
#[derive(Debug, Clone)]
pub struct Options {
    pub connect_timeout: Duration,
    pub total_timeout: Duration,
    /// Wait before the retry when the service sent no `retry-after`.
    pub retry_backoff: Duration,
    /// The user's proxy (ADR-0052). `None` connects to the service directly.
    pub proxy: Option<ProxyAddr>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(20),
            retry_backoff: Duration::from_secs(1),
            proxy: None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Http {
    client: Client,
    retry_backoff: Duration,
    proxy: Option<ProxyAddr>,
}

/// Where a service wants its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyHeader {
    /// `Authorization: Bearer <key>`.
    Bearer,
    /// `X-Subscription-Token: <key>` (Brave).
    SubscriptionToken,
}

/// One request: a GET, or a POST when `body` is set. The key, when there is
/// one, is fetched inside for each attempt.
pub(crate) struct Call<'a> {
    pub url: &'a Url,
    /// A JSON body. `Some` makes this a POST.
    pub body: Option<&'a [u8]>,
    pub key_ref: Option<&'a str>,
    pub key_header: KeyHeader,
}

enum Failure {
    Final(WebError),
    Retry {
        error: WebError,
        wait: Option<Duration>,
    },
}

impl Http {
    pub(crate) fn new(options: &Options) -> Result<Self, WebError> {
        ensure_crypto_provider();
        let mut builder = Client::builder()
            // A redirect would carry the request to a host that was never checked.
            .redirect(reqwest::redirect::Policy::none())
            // Never read HTTP_PROXY or the system proxy.
            .no_proxy()
            .connect_timeout(options.connect_timeout)
            .timeout(options.total_timeout)
            .user_agent(concat!("Serux/", env!("CARGO_PKG_VERSION")));
        if let Some(proxy) = &options.proxy {
            let proxy = Proxy::all(proxy.url())
                .map_err(|_| WebError::BadConfig("proxy could not be used"))?;
            builder = builder.proxy(proxy);
        }
        let client = builder
            .build()
            .map_err(|_| WebError::BadConfig("http client could not be built"))?;
        Ok(Self {
            client,
            retry_backoff: options.retry_backoff,
            proxy: options.proxy.clone(),
        })
    }

    /// Whether requests of this client go through the user's proxy.
    pub(crate) fn via_proxy(&self) -> bool {
        self.proxy.is_some()
    }

    /// Sends and returns the body of a 2xx answer, at most `max_bytes` of it.
    /// 429 and 5xx are retried once; 4xx and redirects are not.
    pub(crate) async fn send(
        &self,
        io: &Io<'_>,
        call: &Call<'_>,
        max_bytes: usize,
    ) -> Result<Vec<u8>, WebError> {
        let mut attempt = 0;
        loop {
            let (error, wait) = match self.try_once(io, call, max_bytes).await {
                Ok(body) => return Ok(body),
                Err(Failure::Final(error)) => return Err(error),
                Err(Failure::Retry { error, wait }) => (error, wait),
            };
            if attempt >= 1 {
                return Err(error);
            }
            let wait = wait.unwrap_or(self.retry_backoff).min(MAX_RETRY_WAIT);
            tokio::time::sleep(wait).await;
            attempt += 1;
        }
    }

    async fn try_once(
        &self,
        io: &Io<'_>,
        call: &Call<'_>,
        max_bytes: usize,
    ) -> Result<Vec<u8>, Failure> {
        check_egress(io, call.url, self.proxy.as_ref())?;
        let request = self.build(io, call)?;
        let response = request.send().await.map_err(|e| Failure::Retry {
            error: transport_error(&e),
            wait: None,
        })?;
        let response = classify(response)?;
        read_capped(response, max_bytes).await
    }

    fn build(&self, io: &Io<'_>, call: &Call<'_>) -> Result<reqwest::RequestBuilder, WebError> {
        let mut request = match call.body {
            Some(body) => self
                .client
                .post(call.url.clone())
                .header("content-type", "application/json")
                .body(body.to_vec()),
            None => self.client.get(call.url.clone()),
        }
        .header("accept", "application/json");
        if let Some(key_ref) = call.key_ref {
            // No key means no request: an unauthenticated call would only fail later.
            let key = io.keys.key(key_ref).ok_or(WebError::Auth)?;
            let (name, bytes) = match call.key_header {
                KeyHeader::Bearer => ("authorization", [b"Bearer ", key.expose()].concat()),
                KeyHeader::SubscriptionToken => ("x-subscription-token", key.expose().to_vec()),
            };
            // The header bytes are a second copy of the key: wipe it too.
            let copy = SecretKey::new(bytes);
            let mut value = HeaderValue::from_bytes(copy.expose())
                .map_err(|_| WebError::BadConfig("key is not a valid header"))?;
            value.set_sensitive(true);
            request = request.header(HeaderName::from_static(name), value);
        }
        Ok(request)
    }
}

impl From<WebError> for Failure {
    fn from(error: WebError) -> Self {
        Self::Final(error)
    }
}

/// The target and, when there is one, the proxy are each judged once.
fn check_egress(io: &Io<'_>, url: &Url, proxy: Option<&ProxyAddr>) -> Result<(), WebError> {
    let port = url
        .port_or_known_default()
        .ok_or(WebError::BadConfig("url without a port"))?;
    let host = url
        .host_str()
        .map(|h| h.trim_start_matches('[').trim_end_matches(']'))
        .unwrap_or_default();
    if !io.egress.allows(host, port) {
        return Err(WebError::EgressDenied);
    }
    match proxy {
        Some(p) if !io.egress.allows_proxy(p.host(), p.port()) => Err(WebError::EgressDenied),
        _ => Ok(()),
    }
}

/// `Unreachable` when the connection could not be made, `Timeout` when it was made
/// and the other end then said nothing in time. A connection to a closed port is
/// not refused at once on every system (Windows waits out the connect timeout), and
/// reqwest calls that a timeout too, so `is_connect` is looked at first.
pub(crate) fn transport_error(error: &reqwest::Error) -> WebError {
    if error.is_connect() {
        WebError::Unreachable
    } else if error.is_timeout() {
        WebError::Timeout
    } else {
        WebError::Unreachable
    }
}

fn classify(response: Response) -> Result<Response, Failure> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    // The body is dropped unread: it may echo the query.
    if status.is_redirection() {
        return Err(WebError::BadResponse("redirect refused").into());
    }
    let wait = retry_after(&response);
    Err(match status {
        StatusCode::TOO_MANY_REQUESTS => Failure::Retry {
            error: WebError::RateLimited {
                retry_after_s: wait.map(|w| w.as_secs()),
            },
            wait,
        },
        s if s.is_server_error() => Failure::Retry {
            error: WebError::RateLimited {
                retry_after_s: wait.map(|w| w.as_secs()),
            },
            wait,
        },
        // 402 is "insufficient balance" (DeepSeek): the account refused the call,
        // which the user fixes the same way as a bad key.
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::PAYMENT_REQUIRED => {
            WebError::Auth.into()
        }
        // The service gave up reading our request. Not retried (DESIGN 4.9.14).
        StatusCode::REQUEST_TIMEOUT => WebError::Timeout.into(),
        _ => WebError::BadResponse("request rejected").into(),
    })
}

fn retry_after(response: &Response) -> Option<Duration> {
    let value = response.headers().get("retry-after")?.to_str().ok()?;
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

async fn read_capped(mut response: Response, max_bytes: usize) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > max_bytes {
                    return Err(WebError::BadResponse("response too large").into());
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(e) => {
                return Err(Failure::Retry {
                    error: transport_error(&e),
                    wait: None,
                })
            }
        }
    }
}
