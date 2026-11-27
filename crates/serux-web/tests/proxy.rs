//! `web_search` and `web_fetch` through a user-configured HTTP proxy (ADR-0052,
//! DESIGN.md 4.9.14, 4.18.2, AC-174). The proxy here is a local test double on
//! loopback. The names used are under `example.test` (reserved, never real), so
//! a lookup on this machine could not succeed: a request that works anyway was
//! resolved by the proxy.

mod common;

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{MockReply, MockServer};
use serux_network::{HostPort, Mode};
use serux_web::{
    http_options, Egress, FetchOptions, Fetched, Fetcher, Io, KeyProvider, ProxyAddr, Resolver,
    SearchQuery, SearchService, SearxngConfig, SecretKey, WebError,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

/// A proxy that writes down the first line of each request and answers it: a
/// forwarded `GET` with a small page, a `CONNECT` with 200 and then silence.
struct TestProxy {
    port: u16,
    lines: Arc<Mutex<Vec<String>>>,
}

impl TestProxy {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&lines);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let first = head.lines().next().unwrap_or_default().to_owned();
                    seen.lock().expect("lock").push(first.clone());
                    let reply = if first.starts_with("CONNECT") {
                        "HTTP/1.1 200 Connection established\r\n\r\n".to_owned()
                    } else {
                        let body = "<html><title>Via</title><body>proxied</body></html>";
                        format!(
                            "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    };
                    let _ = socket.write_all(reply.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self { port, lines }
    }

    fn addr(&self) -> ProxyAddr {
        ProxyAddr::parse(&format!("http://127.0.0.1:{}", self.port)).expect("proxy address")
    }

    fn requests(&self) -> Vec<String> {
        self.lines.lock().expect("lock").clone()
    }
}

/// Records what it was asked and answers from two switches.
struct Policy {
    target: bool,
    proxy: bool,
    targets: Mutex<Vec<(String, u16)>>,
    proxies: Mutex<Vec<(String, u16)>>,
}

impl Policy {
    fn new(target: bool, proxy: bool) -> Self {
        Self {
            target,
            proxy,
            targets: Mutex::new(Vec::new()),
            proxies: Mutex::new(Vec::new()),
        }
    }
}

impl Egress for Policy {
    fn allows(&self, host: &str, port: u16) -> bool {
        self.targets
            .lock()
            .expect("lock")
            .push((host.to_owned(), port));
        self.target
    }

    fn allows_proxy(&self, host: &str, port: u16) -> bool {
        self.proxies
            .lock()
            .expect("lock")
            .push((host.to_owned(), port));
        self.proxy
    }
}

struct NoKeys;

impl KeyProvider for NoKeys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        None
    }
}

/// Counts lookups and answers every one with `answer`.
struct Counting {
    calls: AtomicUsize,
    answer: Vec<IpAddr>,
}

impl Counting {
    fn new(answer: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            answer: answer.iter().map(|a| a.parse().expect("ip")).collect(),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Resolver for Counting {
    fn resolve(&self, _host: &str, _port: u16) -> Vec<IpAddr> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.answer.clone()
    }
}

fn options() -> FetchOptions {
    FetchOptions {
        connect_timeout: Duration::from_millis(500),
        total_timeout: Duration::from_millis(1500),
        max_download: 64 * 1024,
        max_redirects: 3,
    }
}

fn fetcher(proxy: &TestProxy, hosts: Vec<HostPort>, resolver: Arc<Counting>) -> Fetcher {
    Fetcher::new(Mode::Limited, hosts, resolver, options()).with_proxy(Some(proxy.addr()))
}

async fn get(f: &Fetcher, policy: &Policy, url: &str) -> Result<Fetched, WebError> {
    let io = Io {
        egress: policy,
        keys: &NoKeys,
    };
    f.fetch(&io, url).await
}

#[test]
fn proxy_address_must_be_http_host_port_and_nothing_else() {
    for good in [
        "http://127.0.0.1:7890",
        "http://proxy.corp.test:3128",
        "http://[::1]:8080",
    ] {
        assert!(ProxyAddr::parse(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "https://127.0.0.1:7890",
        "socks5://127.0.0.1:1080",
        "127.0.0.1:7890",
        "http://127.0.0.1",
        "http://127.0.0.1:7890/path",
        "http://user:pw@127.0.0.1:7890",
        "http://:7890",
        "http://127.0.0.1:0",
    ] {
        assert!(ProxyAddr::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn proxy_fetch_hands_the_name_over_as_given_and_never_looks_it_up() {
    run(async {
        let proxy = TestProxy::start().await;
        let resolver = Counting::new(&["198.18.0.1"]);
        let f = fetcher(&proxy, vec![], resolver.clone());
        let policy = Policy::new(true, true);

        let got = get(&f, &policy, "http://Docs.Example.Test/guide").await;

        let Ok(Fetched::Page(page)) = got else {
            panic!("expected a page, got {got:?}");
        };
        assert_eq!(page.text, "proxied");
        assert_eq!(
            proxy.requests(),
            ["GET http://docs.example.test/guide HTTP/1.1"]
        );
        assert_eq!(resolver.calls(), 0, "no lookup on this machine");
        assert!(f.via_proxy("http://docs.example.test/guide"));
    });
}

#[test]
fn proxy_connect_names_the_target_host_and_port_for_https() {
    run(async {
        let proxy = TestProxy::start().await;
        let resolver = Counting::new(&["10.0.0.1"]);
        let f = fetcher(&proxy, vec![], resolver.clone());
        let policy = Policy::new(true, true);

        // The tunnel opens and then the test proxy says nothing: only the first
        // line matters here.
        let got = get(&f, &policy, "https://docs.example.test/x").await;

        assert!(got.is_err());
        assert_eq!(proxy.requests(), ["CONNECT docs.example.test:443 HTTP/1.1"]);
        assert_eq!(resolver.calls(), 0);
    });
}

#[test]
fn proxy_and_target_are_each_judged_once_per_request() {
    run(async {
        let proxy = TestProxy::start().await;
        let f = fetcher(&proxy, vec![], Counting::new(&[]));
        let policy = Policy::new(true, true);

        get(&f, &policy, "http://docs.example.test/")
            .await
            .expect("page");

        assert_eq!(
            *policy.targets.lock().expect("lock"),
            [("docs.example.test".to_owned(), 80)]
        );
        assert_eq!(
            *policy.proxies.lock().expect("lock"),
            [("127.0.0.1".to_owned(), proxy.port)]
        );
    });
}

#[test]
fn proxy_refused_by_the_egress_check_means_no_request_at_all() {
    run(async {
        let proxy = TestProxy::start().await;
        let f = fetcher(&proxy, vec![], Counting::new(&[]));

        let got = get(&f, &Policy::new(true, false), "http://docs.example.test/").await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert!(proxy.requests().is_empty());
    });
}

#[test]
fn proxy_is_not_asked_when_the_target_is_refused() {
    run(async {
        let proxy = TestProxy::start().await;
        let f = fetcher(&proxy, vec![], Counting::new(&[]));
        let policy = Policy::new(false, true);

        let got = get(&f, &policy, "http://docs.example.test/").await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert!(policy.proxies.lock().expect("lock").is_empty());
        assert!(proxy.requests().is_empty());
    });
}

#[test]
fn proxy_is_skipped_for_a_loopback_target_which_goes_direct_and_is_checked() {
    run(async {
        let proxy = TestProxy::start().await;
        let server = MockServer::start(vec![MockReply::page("text/plain", b"direct")]).await;
        let hosts = vec![HostPort::new("127.0.0.1", server.port())];
        let f = fetcher(&proxy, hosts, Counting::new(&[]));
        let policy = Policy::new(true, true);

        let url = format!("http://127.0.0.1:{}/", server.port());
        let got = get(&f, &policy, &url).await;

        let Ok(Fetched::Page(page)) = got else {
            panic!("expected a page, got {got:?}");
        };
        assert_eq!(page.text, "direct");
        assert!(proxy.requests().is_empty());
        assert!(policy.proxies.lock().expect("lock").is_empty());
        assert!(!f.via_proxy(&url));
    });
}

#[test]
fn proxy_is_skipped_for_a_listed_private_host_and_its_address_is_still_checked() {
    run(async {
        let proxy = TestProxy::start().await;
        let server = MockServer::start(vec![MockReply::page("text/plain", b"lab")]).await;
        let port = server.port();
        let listed = vec![HostPort::new("lab.example.test", port)];
        let resolver = Counting::new(&["127.0.0.1"]);
        let f = fetcher(&proxy, listed, resolver.clone());
        let url = format!("http://lab.example.test:{port}/");

        let got = get(&f, &Policy::new(true, true), &url).await;

        assert!(matches!(got, Ok(Fetched::Page(_))), "{got:?}");
        assert_eq!(resolver.calls(), 1, "a direct request is looked up");
        assert!(proxy.requests().is_empty());

        // Not listed: the same name goes through the proxy and is not looked up.
        let other = fetcher(&proxy, vec![], resolver.clone());
        assert!(other.via_proxy(&url));
    });
}

#[test]
fn proxy_does_not_make_an_address_in_the_url_readable() {
    run(async {
        let proxy = TestProxy::start().await;
        let f = fetcher(&proxy, vec![], Counting::new(&[]));
        let policy = Policy::new(true, true);

        for url in [
            "http://10.0.0.5/",
            "http://169.254.169.254/",
            "http://[fd00::1]/",
        ] {
            let got = get(&f, &policy, url).await;
            assert_eq!(got.unwrap_err(), WebError::PrivateAddress, "{url}");
        }
        assert!(proxy.requests().is_empty());
    });
}

#[test]
fn proxy_search_connects_to_the_service_name_through_the_proxy() {
    run(async {
        let proxy = TestProxy::start().await;
        let config = SearxngConfig {
            base_url: "https://search.example.test".to_owned(),
            key_ref: None,
        };
        let mut options = http_options(Duration::from_millis(20), 500);
        options.proxy = Some(proxy.addr());
        let service = SearchService::searxng_with(&config, &options).expect("service");
        let policy = Policy::new(true, true);
        let io = Io {
            egress: &policy,
            keys: &NoKeys,
        };
        let query = SearchQuery {
            query: "kernel".to_owned(),
            count: 3,
            recency: None,
            lang: None,
        };

        let got = service.search(&io, &query).await;

        assert!(got.is_err(), "the tunnel carries nothing");
        assert!(service.via_proxy());
        assert_eq!(
            proxy.requests().first().map(String::as_str),
            Some("CONNECT search.example.test:443 HTTP/1.1")
        );
        let targets = policy.targets.lock().expect("lock");
        assert_eq!(targets[0], ("search.example.test".to_owned(), 443));
        let proxies = policy.proxies.lock().expect("lock");
        assert_eq!(proxies[0], ("127.0.0.1".to_owned(), proxy.port));
        // One judgment each per attempt: the retry asks again, nothing more.
        assert_eq!(targets.len(), proxies.len());
    });
}

#[test]
fn proxy_gets_no_connection_until_a_request_is_made() {
    run(async {
        let proxy = TestProxy::start().await;
        let config = SearxngConfig {
            base_url: "https://search.example.test".to_owned(),
            key_ref: None,
        };
        let mut options = http_options(Duration::from_millis(20), 500);
        options.proxy = Some(proxy.addr());

        // Building the service and the fetcher, and asking where a request would go,
        // is not a request.
        let service = SearchService::searxng_with(&config, &options).expect("service");
        let f = fetcher(&proxy, vec![], Counting::new(&[]));
        assert!(service.via_proxy() && f.via_proxy("https://docs.example.test/"));
        tokio::time::sleep(Duration::from_millis(100)).await;

        assert!(proxy.requests().is_empty());
    });
}

#[test]
fn proxy_search_refused_by_the_egress_check_sends_nothing() {
    run(async {
        let proxy = TestProxy::start().await;
        let config = SearxngConfig {
            base_url: "https://search.example.test".to_owned(),
            key_ref: None,
        };
        let mut options = http_options(Duration::from_millis(20), 500);
        options.proxy = Some(proxy.addr());
        let service = SearchService::searxng_with(&config, &options).expect("service");
        let policy = Policy::new(true, false);
        let io = Io {
            egress: &policy,
            keys: &NoKeys,
        };
        let query = SearchQuery {
            query: "kernel".to_owned(),
            count: 3,
            recency: None,
            lang: None,
        };

        let got = service.search(&io, &query).await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert!(proxy.requests().is_empty());
    });
}
