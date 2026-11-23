//! `web_fetch` against a local mock site (DESIGN.md 4.9.14, 4.18.2, AC-113,
//! AC-117). Nothing leaves this machine: names resolve through a scripted
//! resolver, and the mock listens on loopback only.

mod common;

use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{MockReply, MockServer};
use serux_network::{HostPort, Mode};
use serux_web::{
    Egress, FetchOptions, Fetched, Fetcher, Io, KeyProvider, Resolver, SecretKey, WebError,
};

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

struct Policy(bool);

impl Egress for Policy {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        self.0
    }
}

struct NoKeys;

impl KeyProvider for NoKeys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        None
    }
}

/// Answers from a list, one entry per call; the last one repeats.
struct Script {
    answers: Mutex<Vec<Vec<IpAddr>>>,
}

impl Script {
    fn new(answers: Vec<Vec<&str>>) -> Arc<Self> {
        let answers = answers
            .into_iter()
            .map(|a| a.into_iter().map(|s| s.parse().expect("ip")).collect())
            .collect();
        Arc::new(Self {
            answers: Mutex::new(answers),
        })
    }
}

impl Resolver for Script {
    fn resolve(&self, _host: &str, _port: u16) -> Vec<IpAddr> {
        let mut answers = self.answers.lock().expect("lock");
        if answers.len() > 1 {
            answers.remove(0)
        } else {
            answers.first().cloned().unwrap_or_default()
        }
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

/// A fetcher that may reach the mock: loopback, named by `allowed`.
fn fetcher(port: u16, allowed: &[&str], resolver: Arc<Script>) -> Fetcher {
    let hosts = allowed.iter().map(|h| HostPort::new(h, port)).collect();
    Fetcher::new(Mode::Limited, hosts, resolver, options())
}

async fn get(f: &Fetcher, url: &str) -> Result<Fetched, WebError> {
    let (policy, keys) = (Policy(true), NoKeys);
    let io = Io {
        egress: &policy,
        keys: &keys,
    };
    f.fetch(&io, url).await
}

fn page(got: Result<Fetched, WebError>) -> serux_web::FetchPage {
    match got {
        Ok(Fetched::Page(p)) => p,
        other => panic!("expected a page, got {other:?}"),
    }
}

fn literal(server: &MockServer) -> (String, Fetcher) {
    let port = server.port();
    let url = format!("http://127.0.0.1:{port}");
    (
        url,
        fetcher(port, &["127.0.0.1"], Script::new(vec![vec![]])),
    )
}

// --- what comes back ---------------------------------------------------------

#[test]
fn a_page_comes_back_as_text_with_its_title_and_final_address() {
    run(async {
        let html =
            "<html><head><title>Guide</title></head><body><h1>Hello</h1><p>world</p></body></html>";
        let server = MockServer::start(vec![MockReply::page(
            "text/html; charset=utf-8",
            html.as_bytes(),
        )])
        .await;
        let (base, f) = literal(&server);

        let got = page(get(&f, &format!("{base}/guide")).await);

        assert_eq!(got.title, "Guide");
        assert_eq!(got.text, "# Hello\n\nworld");
        assert_eq!(got.status, 200);
        assert_eq!(got.url, format!("{base}/guide"));
        assert!(!got.truncated);
    });
}

#[test]
fn hidden_and_script_text_does_not_get_through() {
    run(async {
        let html = "<p>shown</p><div hidden>SECRET</div><script>SECRET2</script>";
        let server = MockServer::start(vec![MockReply::page("text/html", html.as_bytes())]).await;
        let (base, f) = literal(&server);

        let got = page(get(&f, &format!("{base}/")).await);

        assert_eq!(got.text, "shown");
    });
}

#[test]
fn plain_text_markdown_json_and_xml_are_returned_as_they_are() {
    for (ctype, body) in [
        ("text/plain", "line one\nline two"),
        ("text/markdown", "# Title\n\n- a\n- b"),
        ("application/json", "{\"a\": 1}"),
        ("application/xml", "<a><b>x</b></a>"),
        ("text/xml", "<a/>"),
    ] {
        run(async {
            let server = MockServer::start(vec![MockReply::page(ctype, body.as_bytes())]).await;
            let (base, f) = literal(&server);

            let got = page(get(&f, &format!("{base}/x")).await);

            assert_eq!(got.text, body, "{ctype}");
        });
    }
}

#[test]
fn invisible_characters_are_removed_from_plain_text_too() {
    run(async {
        let body = "a\u{200b}b\u{202e}c";
        let server = MockServer::start(vec![MockReply::page("text/plain", body.as_bytes())]).await;
        let (base, f) = literal(&server);

        assert_eq!(page(get(&f, &format!("{base}/")).await).text, "abc");
    });
}

#[test]
fn the_request_is_fixed_and_carries_no_cookie_and_no_credentials() {
    run(async {
        let server = MockServer::start(vec![MockReply::page("text/plain", b"ok")]).await;
        let (base, f) = literal(&server);

        page(get(&f, &format!("{base}/a?b=1")).await);

        let raw = server.requests()[0].clone();
        let lower = raw.to_ascii_lowercase();
        assert!(raw.starts_with("GET /a?b=1 "), "{raw}");
        assert!(
            lower.contains(&format!("user-agent: serux/{}", env!("CARGO_PKG_VERSION"))),
            "{raw}"
        );
        for banned in ["cookie:", "authorization:", "referer:", "proxy-"] {
            assert!(!lower.contains(banned), "{banned}: {raw}");
        }
    });
}

// --- what is refused by type and encoding ------------------------------------

#[test]
fn other_content_types_are_unsupported() {
    for ctype in [
        "application/pdf",
        "image/png",
        "application/octet-stream",
        "video/mp4",
        "text/css",
    ] {
        run(async {
            let server = MockServer::start(vec![MockReply::page(ctype, b"x")]).await;
            let (base, f) = literal(&server);

            let got = get(&f, &format!("{base}/x")).await;

            assert!(
                matches!(got, Err(WebError::Unsupported(_))),
                "{ctype}: {got:?}"
            );
        });
    }
}

#[test]
fn a_reply_without_a_content_type_is_unsupported() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(200)]).await;
        let (base, f) = literal(&server);

        let got = get(&f, &format!("{base}/x")).await;

        assert!(matches!(got, Err(WebError::Unsupported(_))), "{got:?}");
    });
}

#[test]
fn the_content_type_is_read_without_regard_to_case_or_parameters() {
    run(async {
        let server =
            MockServer::start(vec![MockReply::page("TEXT/Plain ; Charset=UTF-8", b"ok")]).await;
        let (base, f) = literal(&server);

        assert_eq!(page(get(&f, &format!("{base}/")).await).text, "ok");
    });
}

#[test]
fn a_declared_encoding_other_than_utf8_is_unsupported() {
    for ctype in [
        "text/html; charset=gbk",
        "text/plain; charset=iso-8859-1",
        "text/html; charset=\"shift_jis\"",
    ] {
        run(async {
            let server = MockServer::start(vec![MockReply::page(ctype, b"x")]).await;
            let (base, f) = literal(&server);

            let got = get(&f, &format!("{base}/x")).await;

            assert!(
                matches!(got, Err(WebError::Unsupported(_))),
                "{ctype}: {got:?}"
            );
        });
    }
}

#[test]
fn utf8_and_ascii_declarations_are_fine() {
    for ctype in [
        "text/plain; charset=utf-8",
        "text/plain; charset=UTF8",
        "text/plain; charset=us-ascii",
        "text/plain; charset=\"utf-8\"",
    ] {
        run(async {
            let server = MockServer::start(vec![MockReply::page(ctype, b"ok")]).await;
            let (base, f) = literal(&server);

            assert_eq!(
                page(get(&f, &format!("{base}/")).await).text,
                "ok",
                "{ctype}"
            );
        });
    }
}

#[test]
fn a_meta_tag_declaring_another_encoding_is_unsupported() {
    for head in [
        r#"<meta charset="gb2312">"#,
        r#"<META CHARSET=GBK>"#,
        r#"<meta http-equiv="Content-Type" content="text/html; charset=big5">"#,
    ] {
        run(async {
            let html = format!("<html><head>{head}</head><body>x</body></html>");
            let server =
                MockServer::start(vec![MockReply::page("text/html", html.as_bytes())]).await;
            let (base, f) = literal(&server);

            let got = get(&f, &format!("{base}/x")).await;

            assert!(
                matches!(got, Err(WebError::Unsupported(_))),
                "{head}: {got:?}"
            );
        });
    }
}

#[test]
fn a_meta_tag_declaring_utf8_is_fine() {
    run(async {
        let html = r#"<html><head><meta charset="utf-8"></head><body>ok</body></html>"#;
        let server = MockServer::start(vec![MockReply::page("text/html", html.as_bytes())]).await;
        let (base, f) = literal(&server);

        assert_eq!(page(get(&f, &format!("{base}/")).await).text, "ok");
    });
}

#[test]
fn bytes_that_are_not_utf8_are_unsupported_not_guessed() {
    run(async {
        let server = MockServer::start(vec![MockReply::page(
            "text/plain",
            &[b'a', 0xff, 0xfe, b'b'],
        )])
        .await;
        let (base, f) = literal(&server);

        let got = get(&f, &format!("{base}/x")).await;

        assert!(matches!(got, Err(WebError::Unsupported(_))), "{got:?}");
    });
}

// --- size, time, status ----------------------------------------------------

#[test]
fn a_body_over_the_limit_is_cut_and_marked_not_failed() {
    run(async {
        let body = "x".repeat(200_000);
        let server = MockServer::start(vec![MockReply::page("text/plain", body.as_bytes())]).await;
        let (base, f) = literal(&server);

        let got = page(get(&f, &format!("{base}/big")).await);

        assert!(got.truncated);
        assert_eq!(got.text.len(), 64 * 1024, "exactly the limit");
    });
}

#[test]
fn a_cut_in_the_middle_of_a_character_is_not_an_encoding_error() {
    run(async {
        // 64 KiB is not a multiple of 3, so the cut falls inside a 3-byte character.
        let body = "\u{4e2d}".repeat(40_000);
        let server = MockServer::start(vec![MockReply::page("text/plain", body.as_bytes())]).await;
        let (base, f) = literal(&server);

        let got = page(get(&f, &format!("{base}/big")).await);

        assert!(got.truncated);
        assert!(got.text.chars().all(|c| c == '\u{4e2d}'));
    });
}

#[test]
fn a_server_that_says_nothing_times_out() {
    run(async {
        let server = MockServer::start(vec![MockReply::stall()]).await;
        let (base, f) = literal(&server);

        let got = get(&f, &format!("{base}/slow")).await;

        assert_eq!(got.unwrap_err(), WebError::Timeout);
    });
}

#[test]
fn an_error_status_is_reported_with_its_number_and_is_not_retried() {
    for status in [404u16, 403, 410, 429, 500, 503] {
        run(async {
            let server = MockServer::start(vec![MockReply::status(status)]).await;
            let (base, f) = literal(&server);

            let got = get(&f, &format!("{base}/x")).await;

            assert_eq!(got.unwrap_err(), WebError::HttpStatus(status));
            assert_eq!(server.hits(), 1, "{status}: a read is never retried");
        });
    }
}

#[test]
fn a_connection_that_cannot_be_made_is_unreachable() {
    run(async {
        // A port that was just closed.
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            l.local_addr().expect("addr").port()
        };
        let f = fetcher(port, &["127.0.0.1"], Script::new(vec![vec![]]));

        let got = get(&f, &format!("http://127.0.0.1:{port}/")).await;

        assert_eq!(got.unwrap_err(), WebError::Unreachable);
    });
}
