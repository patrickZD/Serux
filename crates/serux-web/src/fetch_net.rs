//! One request of `web_fetch`: the connection goes to the addresses that were
//! checked and nowhere else (DESIGN.md 4.18.2).

use std::net::SocketAddr;

use reqwest::{redirect, Client, Response, Url};

use crate::fetch::FetchOptions;
use crate::http::{ensure_crypto_provider, transport_error};
use crate::WebError;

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

/// The client for one request. `host` is pinned to `addrs` (the port comes from
/// the URL), so no second lookup can send it somewhere the check did not see.
/// No redirects, no system proxy, no cookies, one fixed `User-Agent`.
fn client(options: &FetchOptions, host: &str, addrs: &[SocketAddr]) -> Result<Client, WebError> {
    ensure_crypto_provider();
    Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .connect_timeout(options.connect_timeout)
        .timeout(options.total_timeout)
        .user_agent(concat!("Serux/", env!("CARGO_PKG_VERSION")))
        .resolve_to_addrs(host, addrs)
        .build()
        .map_err(|_| WebError::BadConfig("http client could not be built"))
}

pub(crate) async fn request(
    options: &FetchOptions,
    url: &Url,
    host: &str,
    addrs: &[SocketAddr],
) -> Result<Hop, WebError> {
    let client = client(options, host, addrs)?;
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
