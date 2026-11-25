//! `web_fetch`: redirects, the session cache and the private-address guard
//! (DESIGN.md 4.18.2, AC-113, AC-117). The mock listens on loopback only; names
//! resolve through a scripted resolver, so no DNS server is involved.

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

struct Policy;

impl Egress for Policy {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        true
    }
}

struct NoKeys;

impl KeyProvider for NoKeys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        None
    }
}

struct Script {
    answers: Mutex<Vec<Vec<IpAddr>>>,
    asked: Mutex<Vec<String>>,
}

impl Script {
    fn new(answers: Vec<Vec<&str>>) -> Arc<Self> {
        let answers = answers
            .into_iter()
            .map(|a| a.into_iter().map(|s| s.parse().expect("ip")).collect())
            .collect();
        Arc::new(Self {
            answers: Mutex::new(answers),
            asked: Mutex::new(Vec::new()),
        })
    }

    fn asked(&self) -> usize {
        self.asked.lock().expect("lock").len()
    }
}

impl Resolver for Script {
    fn resolve(&self, host: &str, _port: u16) -> Vec<IpAddr> {
        self.asked.lock().expect("lock").push(host.to_owned());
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

async fn get(f: &Fetcher, url: &str) -> Result<Fetched, WebError> {
    let (policy, keys) = (Policy, NoKeys);
    let io = Io {
        egress: &policy,
        keys: &keys,
    };
    f.fetch(&io, url).await
}

fn ok_page() -> MockReply {
    MockReply::page("text/plain", b"the page")
}

fn lit(port: u16, path: &str) -> String {
    format!("http://127.0.0.1:{port}{path}")
}

fn allowed(port: u16) -> Fetcher {
    Fetcher::new(
        Mode::Limited,
        vec![HostPort::new("127.0.0.1", port)],
        Script::new(vec![vec![]]),
        options(),
    )
}

// --- redirects ---------------------------------------------------------------

#[test]
fn a_redirect_on_the_same_host_is_followed_and_the_final_address_is_reported() {
    run(async {
        let server = MockServer::start(vec![MockReply::redirect(302, "/b"), ok_page()]).await;
        let f = allowed(server.port());

        let got = get(&f, &lit(server.port(), "/a")).await;

        let Ok(Fetched::Page(p)) = got else {
            panic!("{got:?}")
        };
        assert_eq!(p.url, lit(server.port(), "/b"));
        assert_eq!(p.text, "the page");
    });
}

#[test]
fn three_redirects_are_followed_and_the_fourth_is_not() {
    run(async {
        let hops = vec![
            MockReply::redirect(301, "/1"),
            MockReply::redirect(302, "/2"),
            MockReply::redirect(307, "/3"),
            MockReply::redirect(308, "/4"),
            ok_page(),
        ];
        let server = MockServer::start(hops).await;
        let f = allowed(server.port());

        let got = get(&f, &lit(server.port(), "/0")).await;

        assert_eq!(
            got.unwrap_err(),
            WebError::BadResponse("too many redirects")
        );
        assert_eq!(server.hits(), 4, "the original and three followed");
    });
}

#[test]
fn a_redirect_to_another_host_is_reported_and_not_followed() {
    run(async {
        let server = MockServer::start(vec![MockReply::redirect(
            302,
            "http://other.example.test/x",
        )])
        .await;
        let f = allowed(server.port());

        let got = get(&f, &lit(server.port(), "/a")).await;

        assert_eq!(
            got.unwrap(),
            Fetched::Moved {
                url: "http://other.example.test/x".to_owned()
            }
        );
        assert_eq!(server.hits(), 1, "nothing was sent to the new host");
    });
}

#[test]
fn a_redirect_that_only_adds_or_drops_www_is_the_same_host() {
    let a = Fetcher::new(
        Mode::Limited,
        vec![],
        Script::new(vec![vec!["93.184.216.34"]]),
        options(),
    );
    assert!(a.same_site("example.test", "www.example.test"));
    assert!(a.same_site("www.example.test", "example.test"));
    assert!(a.same_site("Example.Test", "WWW.example.test."));
    assert!(!a.same_site("example.test", "docs.example.test"));
    assert!(!a.same_site("example.test", "wwwexample.test"));
    assert!(!a.same_site("example.test", "example.test.evil.test"));
    assert!(!a.same_site("www.example.test", "www.evil.test"));
}

#[test]
fn a_redirect_that_changes_the_port_or_the_scheme_is_another_place() {
    run(async {
        let server =
            MockServer::start(vec![MockReply::redirect(302, "https://127.0.0.1:1/x")]).await;
        let f = allowed(server.port());

        let got = get(&f, &lit(server.port(), "/a")).await;

        assert!(matches!(got, Ok(Fetched::Moved { .. })), "{got:?}");
    });
}

#[test]
fn a_redirect_without_a_usable_location_is_an_error() {
    run(async {
        for reply in [
            MockReply::status(302),
            MockReply::redirect(302, ""),
            MockReply::redirect(302, "ftp://x/y"),
        ] {
            let server = MockServer::start(vec![reply]).await;
            let f = allowed(server.port());

            let got = get(&f, &lit(server.port(), "/a")).await;

            assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
        }
    });
}

// --- the address guard (AC-113) ------------------------------------------------

#[test]
fn a_name_that_resolves_to_a_private_address_is_refused_before_any_connection() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let f = Fetcher::new(
            Mode::Limited,
            vec![],
            Script::new(vec![vec!["10.1.2.3"]]),
            options(),
        );

        let got = get(&f, &format!("http://docs.example.test:{}/", server.port())).await;

        assert_eq!(got.unwrap_err(), WebError::PrivateResolved);
        assert_eq!(server.hits(), 0);
    });
}

#[test]
fn every_kind_of_non_public_address_is_refused() {
    run(async {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.9",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fc00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
        ] {
            let f = Fetcher::new(
                Mode::Limited,
                vec![],
                Script::new(vec![vec![ip]]),
                options(),
            );

            let got = get(&f, "http://docs.example.test:9/").await;

            assert_eq!(got.unwrap_err(), WebError::PrivateResolved, "{ip}");
        }
    });
}

#[test]
fn a_mixed_answer_with_one_private_address_is_refused_whole() {
    run(async {
        let f = Fetcher::new(
            Mode::Limited,
            vec![],
            Script::new(vec![vec!["93.184.216.34", "10.0.0.5"]]),
            options(),
        );

        let got = get(&f, "http://docs.example.test:9/").await;

        assert_eq!(got.unwrap_err(), WebError::PrivateResolved);
    });
}

// AC-175: a proxy's fake-ip mode resolves every name to an address like these.
#[test]
fn a_name_that_resolves_to_a_fake_ip_or_private_address_says_so_for_the_proxy_hint() {
    run(async {
        for ip in ["198.18.0.1", "10.0.0.1"] {
            let f = Fetcher::new(
                Mode::Limited,
                vec![],
                Script::new(vec![vec![ip]]),
                options(),
            );

            let got = get(&f, "http://docs.example.test:9/").await;

            assert_eq!(got.unwrap_err(), WebError::PrivateResolved, "{ip}");
        }
    });
}

#[test]
fn an_address_written_in_the_url_is_judged_like_any_other() {
    run(async {
        let f = Fetcher::new(Mode::Limited, vec![], Script::new(vec![vec![]]), options());

        for url in [
            "http://127.0.0.1:9/",
            "http://[::1]:9/",
            "http://169.254.169.254/latest/",
            "http://0x7f.1/",
            "http://2130706433/",
        ] {
            let got = get(&f, url).await;

            assert!(
                matches!(
                    got,
                    Err(WebError::PrivateAddress) | Err(WebError::BadResponse(_))
                ),
                "{url}: {got:?}"
            );
        }
    });
}

#[test]
fn a_host_and_port_the_user_listed_may_be_private_and_only_that_one() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let port = server.port();
        let script = Script::new(vec![vec!["127.0.0.1"]]);
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("wiki.corp.test", port)],
            script,
            options(),
        );

        let listed = get(&f, &format!("http://wiki.corp.test:{port}/")).await;
        let other_name = get(&f, &format!("http://intranet.corp.test:{port}/")).await;
        let other_port = get(
            &f,
            &format!("http://wiki.corp.test:{}/", port.wrapping_add(1)),
        )
        .await;

        assert!(matches!(listed, Ok(Fetched::Page(_))), "{listed:?}");
        assert_eq!(other_name.unwrap_err(), WebError::PrivateResolved);
        assert_eq!(other_port.unwrap_err(), WebError::PrivateResolved);
    });
}

#[test]
fn the_connection_goes_to_the_address_that_was_checked() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let port = server.port();
        // The name answers with loopback and is listed, so it is let through; the
        // request must then really arrive at 127.0.0.1, not at a second lookup.
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("docs.example.test", port)],
            Script::new(vec![vec!["127.0.0.1"]]),
            options(),
        );

        get(&f, &format!("http://docs.example.test:{port}/"))
            .await
            .expect("page");

        assert_eq!(server.hits(), 1);
        let host_header = server.requests()[0].to_ascii_lowercase();
        assert!(
            host_header.contains(&format!("host: docs.example.test:{port}")),
            "{host_header}"
        );
    });
}

#[test]
fn a_second_answer_that_turns_private_cannot_move_a_fetch_that_was_already_checked() {
    run(async {
        // DNS rebinding: first public, then private. A redirect on the same host
        // makes a second connection; it must go to the first, checked address.
        let server = MockServer::start(vec![MockReply::redirect(302, "/b"), ok_page()]).await;
        let port = server.port();
        let script = Script::new(vec![vec!["127.0.0.1"], vec!["10.9.9.9"]]);
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("docs.example.test", port)],
            script,
            options(),
        );

        let got = get(&f, &format!("http://docs.example.test:{port}/a")).await;

        let Ok(Fetched::Page(p)) = got else {
            panic!("{got:?}")
        };
        assert_eq!(p.text, "the page");
        assert_eq!(server.hits(), 2, "both requests went to the first answer");
    });
}

#[test]
fn a_first_public_answer_is_enough_the_name_is_looked_up_once_per_fetch() {
    run(async {
        let server = MockServer::start(vec![MockReply::redirect(302, "/b"), ok_page()]).await;
        let port = server.port();
        let script = Script::new(vec![vec!["127.0.0.1"]]);
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("docs.example.test", port)],
            script.clone(),
            options(),
        );

        get(&f, &format!("http://docs.example.test:{port}/a"))
            .await
            .expect("page");

        assert_eq!(script.asked(), 1);
    });
}

#[test]
fn in_disabled_mode_only_loopback_is_reached() {
    run(async {
        let f = Fetcher::new(
            Mode::Disabled,
            vec![],
            Script::new(vec![vec!["93.184.216.34"]]),
            options(),
        );

        let got = get(&f, "http://docs.example.test/").await;

        assert_eq!(got.unwrap_err(), WebError::PrivateAddress);
    });
}

#[test]
fn a_name_that_resolves_to_nothing_is_unreachable() {
    run(async {
        let f = Fetcher::new(Mode::Limited, vec![], Script::new(vec![vec![]]), options());

        let got = get(&f, "http://nothing.example.test/").await;

        assert_eq!(got.unwrap_err(), WebError::Unreachable);
    });
}

// --- what is not a fetchable address --------------------------------------------

#[test]
fn urls_that_are_not_plain_http_or_https_are_refused_before_anything_happens() {
    run(async {
        let f = allowed(9);
        for url in [
            "ftp://x.example.test/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "http://user:pass@x.example.test/",
            "http://user@x.example.test/",
            "http://:pass@x.example.test/",
            "http://x.example.test:0/",
            "not a url",
            "",
            "//x.example.test/",
        ] {
            let got = get(&f, url).await;

            assert!(matches!(got, Err(WebError::InvalidUrl)), "{url}: {got:?}");
        }
        let long = format!("http://x.example.test/{}", "a".repeat(2100));
        assert!(matches!(get(&f, &long).await, Err(WebError::InvalidUrl)));
    });
}

// --- the cache ----------------------------------------------------------------

#[test]
fn the_same_address_twice_in_a_turn_is_fetched_once() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let f = allowed(server.port());
        let url = lit(server.port(), "/a");

        let first = get(&f, &url).await.expect("first");
        let second = get(&f, &url).await.expect("second");

        assert_eq!(first, second);
        assert_eq!(server.hits(), 1);
    });
}

#[test]
fn addresses_that_differ_only_in_spelling_share_one_entry() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let port = server.port();
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("docs.example.test", port)],
            Script::new(vec![vec!["127.0.0.1"]]),
            options(),
        );

        for url in [
            format!("http://docs.example.test:{port}/a#top"),
            format!("http://DOCS.example.test:{port}/a"),
            format!("http://docs.example.test.:{port}/a"),
        ] {
            get(&f, &url).await.expect("page");
        }

        assert_eq!(server.hits(), 1);
    });
}

#[test]
fn a_different_path_or_query_is_a_different_page() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let f = allowed(server.port());

        get(&f, &lit(server.port(), "/a")).await.expect("a");
        get(&f, &lit(server.port(), "/b")).await.expect("b");
        get(&f, &lit(server.port(), "/a?x=1")).await.expect("a?x");

        assert_eq!(server.hits(), 3);
    });
}

#[test]
fn a_failure_is_not_cached() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(500), ok_page()]).await;
        let f = allowed(server.port());
        let url = lit(server.port(), "/a");

        assert!(get(&f, &url).await.is_err());
        let second = get(&f, &url).await;

        assert!(matches!(second, Ok(Fetched::Page(_))), "{second:?}");
    });
}

#[test]
fn a_new_turn_starts_with_an_empty_cache() {
    run(async {
        let server = MockServer::start(vec![ok_page()]).await;
        let f = allowed(server.port());
        let url = lit(server.port(), "/a");
        get(&f, &url).await.expect("first");

        f.new_turn();
        get(&f, &url).await.expect("second");

        assert_eq!(server.hits(), 2);
    });
}

#[test]
fn a_refused_target_is_asked_about_again_each_time() {
    run(async {
        let f = Fetcher::new(
            Mode::Limited,
            vec![],
            Script::new(vec![vec!["10.0.0.1"]]),
            options(),
        );

        for _ in 0..2 {
            assert_eq!(
                get(&f, "http://docs.example.test:9/").await.unwrap_err(),
                WebError::PrivateResolved
            );
        }
    });
}

#[test]
fn the_policy_is_asked_for_every_host_that_is_connected_to() {
    run(async {
        struct Count(Mutex<Vec<(String, u16)>>);
        impl Egress for Count {
            fn allows(&self, host: &str, port: u16) -> bool {
                self.0.lock().expect("lock").push((host.to_owned(), port));
                true
            }
        }
        let server = MockServer::start(vec![MockReply::redirect(302, "/b"), ok_page()]).await;
        let f = allowed(server.port());
        let (policy, keys) = (Count(Mutex::new(Vec::new())), NoKeys);
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        f.fetch(&io, &lit(server.port(), "/a")).await.expect("page");

        let asked = policy.0.lock().expect("lock").clone();
        assert_eq!(asked.len(), 2, "once for each request: {asked:?}");
        assert!(asked
            .iter()
            .all(|(h, p)| h == "127.0.0.1" && *p == server.port()));
    });
}

#[test]
fn a_refusal_by_the_policy_makes_no_connection_and_no_lookup() {
    run(async {
        struct Deny;
        impl Egress for Deny {
            fn allows(&self, _: &str, _: u16) -> bool {
                false
            }
        }
        let server = MockServer::start(vec![ok_page()]).await;
        let script = Script::new(vec![vec!["127.0.0.1"]]);
        let f = Fetcher::new(
            Mode::Limited,
            vec![HostPort::new("docs.example.test", server.port())],
            script.clone(),
            options(),
        );
        let (policy, keys) = (Deny, NoKeys);
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = f
            .fetch(&io, &format!("http://docs.example.test:{}/", server.port()))
            .await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert_eq!(server.hits(), 0);
        assert_eq!(
            script.asked(),
            0,
            "a name that is not allowed is not even looked up"
        );
    });
}
