//! Test search server on loopback. Never contacts anything else. Reply `n` goes
//! to connection `n`; the last reply repeats. Shared by the integration tests
//! of this crate.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// One scripted HTTP reply.
#[derive(Debug, Clone)]
pub struct MockReply {
    status: u16,
    headers: Vec<String>,
    body: Vec<u8>,
    /// Keep the connection open without answering, for timeout tests.
    stall: bool,
}

impl MockReply {
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec!["content-type: application/json".to_owned()],
            body: body.as_bytes().to_vec(),
            stall: false,
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            stall: false,
        }
    }

    /// A 200 with a content type and a body of any bytes.
    pub fn page(content_type: &str, body: &[u8]) -> Self {
        Self {
            status: 200,
            headers: vec![format!("content-type: {content_type}")],
            body: body.to_vec(),
            stall: false,
        }
    }

    /// A redirect. `{base}` in `location` becomes this server's own address.
    pub fn redirect(status: u16, location: &str) -> Self {
        Self::status(status).with_header(&format!("location: {location}"))
    }

    /// The reply with `{base}` in its headers replaced by `base`.
    fn at(&self, base: &str) -> Self {
        let mut copy = self.clone();
        copy.headers = copy
            .headers
            .iter()
            .map(|h| h.replace("{base}", base))
            .collect();
        copy
    }

    /// Accepts the request and then says nothing.
    pub fn stall() -> Self {
        Self {
            stall: true,
            ..Self::status(200)
        }
    }

    pub fn with_header(mut self, line: &str) -> Self {
        self.headers.push(line.to_owned());
        self
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = format!("HTTP/1.1 {} X\r\n", self.status).into_bytes();
        for h in &self.headers {
            out.extend_from_slice(format!("{h}\r\n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "content-length: {}\r\nconnection: close\r\n\r\n",
                self.body.len()
            )
            .as_bytes(),
        );
        out.extend_from_slice(&self.body);
        out
    }
}

pub struct MockServer {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl MockServer {
    /// Starts on a free loopback port. Must run inside a tokio runtime.
    pub async fn start(replies: Vec<MockReply>) -> Self {
        assert!(!replies.is_empty(), "a mock server needs a reply");
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (h, r) = (hits.clone(), requests.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let n = h.fetch_add(1, Ordering::SeqCst);
                let reply = replies[n.min(replies.len() - 1)].at(&format!("http://{addr}"));
                let seen = read_request(&mut sock).await;
                r.lock().expect("lock").push(seen);
                if reply.stall {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                } else {
                    let _ = sock.write_all(&reply.bytes()).await;
                }
            }
        });
        Self {
            addr,
            hits,
            requests,
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Connections accepted so far.
    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    /// The request text of every connection, headers included.
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("lock").clone()
    }
}

async fn read_request(sock: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = sock.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if request_complete(&buf) {
            break;
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

/// The headers have ended and, for a POST, the whole body has arrived.
fn request_complete(buf: &[u8]) -> bool {
    let Some(split) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..split]).to_ascii_lowercase();
    let len = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    buf.len() >= split + 4 + len
}
