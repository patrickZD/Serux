//! One request of `web_fetch`: the connection goes to the addresses that were
//! checked and nowhere else (DESIGN.md 4.18.2), or to the user's proxy with the
//! name as it is (ADR-0052).

use std::net::SocketAddr;

use reqwest::{redirect, Client, ClientBuilder, Proxy, Response, Url};

use crate::fetch::FetchOptions;
use crate::http::{ensure_crypto_provider, transport_error};
use crate::{ProxyAddr, WebError};

/// What one request came back with.
pub(crate) enum Hop {
    Page {
        status: u16,
        content_type: String,
        bytes: Vec<u8>,
        /// The body was longer than the limit and was cut there.
        truncated: bool,
    },
    Redirect {
        location: Option<String>,
    },
}

const REDIRECTS: [u16; 5] = [301, 302, 303, 307, 308];

/// No redirects, no system proxy, no cookies, one fixed `User-Agent`.
fn builder(options: &FetchOptions) -> ClientBuilder {
    ensure_crypto_provider();
    Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(options.connect_timeout)
        .timeout(options.total_timeout)
        .user_agent(concat!("Serux/", env!("CARGO_PKG_VERSION")))
}

/// The client for one direct request. `host` is pinned to `addrs` (the port comes
/// from the URL), so no second lookup can send it somewhere the check did not see.
fn client(options: &FetchOptions, host: &str, addrs: &[SocketAddr]) -> Result<Client, WebError> {
    builder(options)
        .resolve_to_addrs(host, addrs)
        .build()
        .map_err(|_| WebError::BadConfig("http client could not be built"))
}

/// The client for a request through the user's proxy. Nothing is pinned: the name
/// goes to the proxy as it is and this machine never looks it up (ADR-0052 P3).
fn client_via(options: &FetchOptions, proxy: &ProxyAddr) -> Result<Client, WebError> {
    let proxy =
        Proxy::all(proxy.url()).map_err(|_| WebError::BadConfig("proxy could not be used"))?;
    builder(options)
        .proxy(proxy)
        .build()
        .map_err(|_| WebError::BadConfig("http client could not be built"))
}

pub(crate) async fn request(
    options: &FetchOptions,
    url: &Url,
    host: &str,
    addrs: &[SocketAddr],
) -> Result<Hop, WebError> {
    send(client(options, host, addrs)?, options, url).await
}

pub(crate) async fn request_via(
    options: &FetchOptions,
    url: &Url,
    proxy: &ProxyAddr,
) -> Result<Hop, WebError> {
    send(client_via(options, proxy)?, options, url).await
}

async fn send(client: Client, options: &FetchOptions, url: &Url) -> Result<Hop, WebError> {
    let response = client
        .get(url.clone())
        .header(
            "accept",
            "text/html,text/plain,text/markdown,application/json,application/xml;q=0.9,*/*;q=0.1",
        )
        .send()
        .await
        .map_err(|e| transport_error(&e))?;
    let status = response.status().as_u16();
    if REDIRECTS.contains(&status) {
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        return Ok(Hop::Redirect { location });
    }
    if !(200..300).contains(&status) {
        // The body is not read: it is not what was asked for.
        return Err(WebError::HttpStatus(status));
    }
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    // The type is judged before the body is read, so a PDF is not downloaded.
    crate::fetch_body::kind_of(&crate::fetch_body::essence(&content_type))?;
    let (bytes, truncated) = read_capped(response, options.max_download).await?;
    Ok(Hop::Page {
        status,
        content_type,
        bytes,
        truncated,
    })
}

/// At most `max` bytes of the body. More than that is not an error: the part that
/// was read is kept and marked as cut.
async fn read_capped(mut response: Response, max: usize) -> Result<(Vec<u8>, bool), WebError> {
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let room = max - body.len();
                if chunk.len() > room {
                    body.extend_from_slice(&chunk[..room]);
                    return Ok((body, true));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok((body, false)),
            Err(e) => return Err(transport_error(&e)),
        }
    }
}
