//! SearXNG adapter behaviour against the local mock server (DESIGN.md 4.10.4).
//! No real service is contacted.

use std::sync::Mutex;
use std::time::Duration;

mod common;

use common::{MockReply, MockServer};
use serux_web::http_options;
use serux_web::{
    Egress, Io, KeyProvider, Lang, Recency, SearchQuery, SearchService, SearxngConfig, SecretKey,
    WebError,
};

const SECRET: &str = "sk-web-SECRET-0123456789";

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

struct Policy {
    allow: bool,
    asked: Mutex<Vec<(String, u16)>>,
}

impl Policy {
    fn new(allow: bool) -> Self {
        Self {
            allow,
            asked: Mutex::new(Vec::new()),
        }
    }
}

impl Egress for Policy {
    fn allows(&self, host: &str, port: u16) -> bool {
        self.asked
            .lock()
            .expect("lock")
            .push((host.to_owned(), port));
        self.allow
    }
}

struct Keys(Option<&'static str>);

impl KeyProvider for Keys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        self.0.map(|k| SecretKey::new(k.as_bytes().to_vec()))
    }
}

fn query(count: usize) -> SearchQuery {
    SearchQuery {
        query: "kernel panic on boot".to_owned(),
        count,
        recency: None,
        lang: None,
    }
}

fn service(server: &MockServer, key_ref: Option<&str>) -> SearchService {
    let config = SearxngConfig {
        base_url: server.base_url(),
        key_ref: key_ref.map(str::to_owned),
    };
    SearchService::searxng_with(&config, &http_options(Duration::from_millis(20), 300))
        .expect("service")
}

fn three_results() -> String {
    r#"{"results":[
        {"title":"One","url":"https://a.test/1","content":"first"},
        {"title":"Two","url":"https://b.test/2","content":"second"},
        {"title":"Three","url":"https://c.test/3","content":"third"}]}"#
        .to_owned()
}

#[test]
fn a_search_returns_the_hits_in_order() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 3);
        assert_eq!(got.hits[0].title, "One");
        assert_eq!(got.hits[2].url, "https://c.test/3");
    });
}

#[test]
fn the_request_carries_the_query_format_and_filters() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };
        let mut q = query(5);
        q.query = "a b&c".to_owned();
        q.recency = Some(Recency::Week);
        q.lang = Some(Lang::Zh);

        service(&server, None)
            .search(&io, &q)
            .await
            .expect("results");

        let line = server.requests()[0]
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        assert!(line.starts_with("GET /search?"), "{line}");
        assert!(line.contains("q=a+b%26c"), "{line}");
        assert!(line.contains("format=json"), "{line}");
        assert!(line.contains("time_range=week"), "{line}");
        assert!(line.contains("language=zh"), "{line}");
    });
}

#[test]
fn no_filter_means_no_filter_parameter() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        let line = server.requests()[0]
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        assert!(
            !line.contains("time_range") && !line.contains("language"),
            "{line}"
        );
    });
}

#[test]
fn a_hit_without_a_url_is_not_a_result() {
    run(async {
        let body = r#"{"results":[
            {"title":"No link","content":"x"},
            {"title":"Blank link","url":"  ","content":"y"},
            {"title":"Good","url":"https://a.test/1","content":"z"}]}"#;
        let server = MockServer::start(vec![MockReply::json(200, body)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 1);
        assert_eq!(got.hits[0].title, "Good");
    });
}

#[test]
fn only_count_hits_come_back() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None)
            .search(&io, &query(2))
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 2);
    });
}

#[test]
fn an_empty_result_list_is_not_an_error() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, r#"{"results":[]}"#)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        assert!(got.hits.is_empty());
    });
}

#[test]
fn an_answer_that_is_not_json_is_a_bad_response() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, "<html>nope</html>")]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
    });
}

#[test]
fn json_without_a_results_list_is_a_bad_response() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, r#"{"error":"x"}"#)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
    });
}

#[test]
fn a_429_is_retried_once_and_a_good_second_answer_wins() {
    run(async {
        let server = MockServer::start(vec![
            MockReply::status(429).with_header("retry-after: 0"),
            MockReply::json(200, &three_results()),
        ])
        .await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 3);
        assert_eq!(server.hits(), 2);
    });
}

#[test]
fn a_5xx_is_retried_once_then_reported_as_rate_limited() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(503)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert!(matches!(got, Err(WebError::RateLimited { .. })), "{got:?}");
        assert_eq!(server.hits(), 2, "one try and one retry, no more");
    });
}

#[test]
fn the_retry_after_the_service_sent_is_reported() {
    run(async {
        let server =
            MockServer::start(vec![MockReply::status(429).with_header("retry-after: 0")]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert_eq!(
            got.unwrap_err(),
            WebError::RateLimited {
                retry_after_s: Some(0)
            }
        );
    });
}

#[test]
fn a_401_is_auth_and_is_not_retried() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(401)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert_eq!(got.unwrap_err(), WebError::Auth);
        assert_eq!(server.hits(), 1);
    });
}

#[test]
fn a_403_is_auth_too() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(403)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        assert_eq!(
            service(&server, None)
                .search(&io, &query(5))
                .await
                .unwrap_err(),
            WebError::Auth
        );
    });
}

#[test]
fn a_redirect_is_an_error_and_its_target_is_not_requested() {
    run(async {
        let server = MockServer::start(vec![
            MockReply::status(302).with_header("location: http://127.0.0.1:9/elsewhere")
        ])
        .await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
        assert_eq!(server.hits(), 1);
        assert_eq!(
            policy.asked.lock().expect("lock").len(),
            1,
            "the target was never checked"
        );
    });
}

#[test]
fn a_service_that_says_nothing_times_out() {
    run(async {
        let server = MockServer::start(vec![MockReply::stall()]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert_eq!(got.unwrap_err(), WebError::Timeout);
    });
}

#[test]
fn a_refused_target_makes_no_connection() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(false), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, None).search(&io, &query(5)).await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert_eq!(server.hits(), 0);
        assert_eq!(
            policy.asked.lock().expect("lock")[0],
            ("127.0.0.1".to_owned(), server.port())
        );
    });
}

#[test]
fn the_key_goes_in_a_bearer_header_and_not_in_the_url() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server, Some("cred://search/home"))
            .search(&io, &query(5))
            .await
            .expect("results");

        let seen = server.requests()[0].clone();
        let first_line = seen.lines().next().unwrap_or_default();
        assert!(!first_line.contains(SECRET));
        assert!(seen
            .to_ascii_lowercase()
            .contains(&format!("authorization: bearer {SECRET}").to_ascii_lowercase()));
    });
}

#[test]
fn a_key_that_cannot_be_read_means_no_request() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server, Some("cred://search/home"))
            .search(&io, &query(5))
            .await;

        assert_eq!(got.unwrap_err(), WebError::Auth);
        assert_eq!(server.hits(), 0);
    });
}

#[test]
fn no_key_reference_means_no_authorization_header() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server, None)
            .search(&io, &query(5))
            .await
            .expect("results");

        assert!(!server.requests()[0]
            .to_ascii_lowercase()
            .contains("authorization"));
    });
}

#[test]
fn the_key_is_not_in_debug_output_or_error_text() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(401)]).await;
        let (policy, keys) = (Policy::new(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };
        let svc = service(&server, Some("cred://search/home"));

        let err = svc.search(&io, &query(5)).await.unwrap_err();

        for text in [
            format!("{err}"),
            format!("{err:?}"),
            format!("{svc:?}"),
            format!("{:?}", SecretKey::new(SECRET.into())),
        ] {
            assert!(!text.contains(SECRET), "{text}");
        }
    });
}

#[test]
fn an_error_text_names_neither_the_query_nor_the_target() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(401)]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let err = service(&server, None)
            .search(&io, &query(5))
            .await
            .unwrap_err();

        let text = format!("{err} {err:?}");
        assert!(
            !text.contains("kernel") && !text.contains("127.0.0.1"),
            "{text}"
        );
    });
}

#[test]
fn a_plain_http_address_that_is_not_loopback_is_refused_at_construction() {
    let config = SearxngConfig {
        base_url: "http://search.example.test".to_owned(),
        key_ref: None,
    };

    assert!(matches!(
        SearchService::searxng(&config),
        Err(WebError::BadConfig(_))
    ));
}

#[test]
fn a_base_url_with_a_query_or_user_info_is_refused() {
    for url in [
        "https://search.example.test/?x=1",
        "https://user:pw@search.example.test",
        "ftp://search.example.test",
        "not a url",
    ] {
        let config = SearxngConfig {
            base_url: url.to_owned(),
            key_ref: None,
        };
        assert!(
            matches!(SearchService::searxng(&config), Err(WebError::BadConfig(_))),
            "{url}"
        );
    }
}

#[test]
fn the_service_reports_the_host_and_port_for_the_whitelist() {
    let config = SearxngConfig {
        base_url: "https://search.example.test:8443/base".to_owned(),
        key_ref: None,
    };

    let svc = SearchService::searxng(&config).expect("service");

    assert_eq!(svc.target(), ("search.example.test".to_owned(), 8443));
}

#[test]
fn a_base_path_is_kept_in_front_of_search() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, &three_results())]).await;
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };
        let config = SearxngConfig {
            base_url: format!("{}/searx/", server.base_url()),
            key_ref: None,
        };
        let svc =
            SearchService::searxng_with(&config, &http_options(Duration::from_millis(20), 300))
                .expect("service");

        svc.search(&io, &query(5)).await.expect("results");

        let line = server.requests()[0]
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        assert!(line.starts_with("GET /searx/search?"), "{line}");
    });
}
