//! The single egress point for model requests (DESIGN.md section 4.10.3).
//!
//! T48 builds the client only: the `ring` crypto provider, no redirects, no
//! system proxy. The egress check, retries and streaming arrive in T49.

use std::sync::Once;
use std::time::Duration;

use crate::LlmError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static INSTALL_PROVIDER: Once = Once::new();

pub struct HttpTransport {
    #[cfg_attr(not(test), allow(dead_code))] // Used by the adapters from T49.
    client: reqwest::Client,
}

impl HttpTransport {
    pub fn new() -> Result<Self, LlmError> {
        // reqwest is built with `rustls-no-provider`: without a process-wide
        // provider the first TLS use panics. An error here only means another
        // provider was installed first, which is fine.
        INSTALL_PROVIDER.call_once(|| {
            let _ = rustls::crypto::ring::default_provider().install_default();
        });
        let client = reqwest::Client::builder()
            // A redirect would carry the request to a host that was never checked.
            .redirect(reqwest::redirect::Policy::none())
            // Never read HTTP_PROXY or the system proxy; endpoints name their own.
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| LlmError::Protocol("http client could not be built"))?;
        Ok(Self { client })
    }

    #[cfg(test)]
    pub(crate) async fn probe_status(&self, url: &str) -> Result<u16, LlmError> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|_| LlmError::Network)?;
        Ok(response.status().as_u16())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
            let transport = HttpTransport::new().expect("transport");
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
            let transport = HttpTransport::new().expect("transport");
            let status = transport
                .probe_status(&format!("http://127.0.0.1:{port}/"))
                .await
                .expect("request");
            assert_eq!(status, 302);
        });
    }
}
