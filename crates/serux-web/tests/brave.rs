//! Brave adapter against the local mock server (DESIGN.md 4.10.4). The response
//! fixture follows the shape in Brave's documentation; no real service is
//! contacted.

mod common;

use std::sync::Mutex;
use std::time::Duration;

use common::{MockReply, MockServer};
use serux_web::{
    http_options, Egress, Io, KeyProvider, KeyedConfig, Lang, Recency, SearchQuery, SearchService,
    SecretKey, WebError,
};

const SECRET: &str = "BSA-web-SECRET-0123456789";
const FIXTURE: &str = include_str!("../../../tests/fixtures/web/brave-search.json");

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

struct Policy(bool, Mutex<usize>);

impl Egress for Policy {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        *self.1.lock().expect("lock") += 1;
        self.0
    }
}

struct Keys(Option<&'static str>);

impl KeyProvider for Keys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        self.0.map(|k| SecretKey::new(k.as_bytes().to_vec()))
    }
}

fn query() -> SearchQuery {
    SearchQuery {
        query: "device tree overlay".to_owned(),
        count: 5,
        recency: None,
        lang: None,
    }
}

fn service(server: &MockServer) -> SearchService {
    let config = KeyedConfig {
        key_ref: "cred://search/brave".to_owned(),
    };
    let options = http_options(Duration::from_millis(20), 300);
    SearchService::brave_at(&server.base_url(), &config, &options).expect("service")
}

fn request_line(server: &MockServer) -> String {
    server.requests()[0]
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn the_fixture_gives_three_hits_with_the_description_as_snippet() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 3);
        assert_eq!(got.hits[0].title, "Device Tree Overlays - Example Docs");
        assert_eq!(got.hits[0].url, "https://docs.example.test/dt-overlays");
        assert!(got.hits[0].snippet.starts_with("How a device tree overlay"));
        assert_eq!(got.hits[2].url, "https://man.example.test/dtc");
    });
}

#[test]
fn the_request_is_a_get_with_the_query_and_the_token_header() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        let line = request_line(&server);
        assert!(line.starts_with("GET /res/v1/web/search?"), "{line}");
        assert!(line.contains("q=device+tree+overlay"), "{line}");
        assert!(line.contains("count=5"), "{line}");
        let all = server.requests()[0].to_ascii_lowercase();
        assert!(all.contains(&format!(
            "x-subscription-token: {}",
            SECRET.to_ascii_lowercase()
        )));
        assert!(!all.contains("authorization:"), "Brave does not use Bearer");
        assert!(!line.contains(SECRET), "the key must not be in the URL");
    });
}

#[test]
fn recency_maps_to_the_freshness_codes() {
    let cases = [
        (Recency::Day, "freshness=pd"),
        (Recency::Week, "freshness=pw"),
        (Recency::Month, "freshness=pm"),
        (Recency::Year, "freshness=py"),
    ];
    for (recency, want) in cases {
        run(async {
            let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
            let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
            let io = Io {
                egress: &policy,
                keys: &keys,
            };
            let mut q = query();
            q.recency = Some(recency);

            service(&server).search(&io, &q).await.expect("results");

            assert!(request_line(&server).contains(want), "{recency:?}");
        });
    }
}

#[test]
fn the_language_maps_to_search_lang() {
    for (lang, want) in [
        (Lang::Zh, "search_lang=zh-hans"),
        (Lang::En, "search_lang=en"),
    ] {
        run(async {
            let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
            let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
            let io = Io {
                egress: &policy,
                keys: &keys,
            };
            let mut q = query();
            q.lang = Some(lang);

            service(&server).search(&io, &q).await.expect("results");

            assert!(request_line(&server).contains(want), "{lang:?}");
        });
    }
}

#[test]
fn no_filter_means_no_filter_parameter() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        let line = request_line(&server);
        assert!(
            !line.contains("freshness") && !line.contains("search_lang"),
            "{line}"
        );
    });
}

#[test]
fn an_answer_without_a_web_object_is_an_empty_result() {
    run(async {
        let body = r#"{"type":"search","query":{"original":"x","more_results_available":false}}"#;
        let server = MockServer::start(vec![MockReply::json(200, body)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        assert!(got.hits.is_empty());
    });
}

#[test]
fn an_answer_that_is_not_json_is_a_bad_response() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, "<html></html>")]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
    });
}

#[test]
fn a_401_is_auth_and_is_not_retried() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(401)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert_eq!(got.unwrap_err(), WebError::Auth);
        assert_eq!(server.hits(), 1);
    });
}

#[test]
fn a_429_is_retried_once_and_the_second_answer_wins() {
    run(async {
        let server = MockServer::start(vec![
            MockReply::status(429).with_header("retry-after: 0"),
            MockReply::json(200, FIXTURE),
        ])
        .await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        assert_eq!(got.hits.len(), 3);
        assert_eq!(server.hits(), 2);
    });
}

#[test]
fn a_service_that_keeps_answering_429_is_rate_limited_after_one_retry() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(429)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert!(matches!(got, Err(WebError::RateLimited { .. })), "{got:?}");
        assert_eq!(server.hits(), 2);
    });
}

#[test]
fn a_missing_key_means_no_request() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(None));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert_eq!(got.unwrap_err(), WebError::Auth);
        assert_eq!(server.hits(), 0);
    });
}

#[test]
fn a_refused_target_makes_no_connection() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(false, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert_eq!(got.unwrap_err(), WebError::EgressDenied);
        assert_eq!(server.hits(), 0);
    });
}

#[test]
fn the_key_is_in_neither_debug_output_nor_error_text() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(500)]).await;
        let (policy, keys) = (Policy(true, Mutex::new(0)), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };
        let svc = service(&server);

        let err = svc.search(&io, &query()).await.unwrap_err();

        for text in [format!("{svc:?}"), format!("{err:?}"), err.to_string()] {
            assert!(!text.contains(SECRET), "{text}");
        }
    });
}

#[test]
fn the_fixed_address_is_the_one_in_the_whitelist() {
    let config = KeyedConfig {
        key_ref: "cred://search/brave".to_owned(),
    };

    let svc = SearchService::brave(&config).expect("service");

    assert_eq!(svc.target(), ("api.search.brave.com".to_owned(), 443));
}
