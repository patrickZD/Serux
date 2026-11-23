//! DeepSeek Search API adapter against the local mock server (DESIGN.md 4.10.4).
//! The response fixture follows the shape in DeepSeek's documentation; no real
//! service is contacted.

mod common;

use std::time::Duration;

use common::{MockReply, MockServer};
use serux_web::{
    http_options, Egress, Io, KeyProvider, KeyedConfig, Lang, Recency, SearchQuery, SearchService,
    SecretKey, WebError,
};

const SECRET: &str = "sk-ds-SECRET-0123456789";
const FIXTURE: &str = include_str!("../../../tests/fixtures/web/deepseek-search.json");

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
        key_ref: "cred://search/deepseek".to_owned(),
    };
    let options = http_options(Duration::from_millis(20), 300);
    SearchService::deepseek_at(&server.base_url(), &config, &options).expect("service")
}

/// The JSON body of the first request.
fn first_body(server: &MockServer) -> serde_json::Value {
    let raw = server.requests()[0].clone();
    let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default();
    serde_json::from_str(body).expect("the request body is json")
}

#[test]
fn the_fixture_gives_three_hits_with_the_snippet_field() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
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
        assert!(got.hits[0].snippet.starts_with("How a device tree overlay"));
        assert_eq!(
            got.hits[1].url,
            "https://forum.example.test/t/overlay-fails"
        );
    });
}

#[test]
fn the_request_is_a_json_post_with_a_bearer_key() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        service(&server)
            .search(&io, &query())
            .await
            .expect("results");

        let raw = server.requests()[0].clone();
        assert!(raw.starts_with("POST /v1/tools/search "), "{raw}");
        let lower = raw.to_ascii_lowercase();
        assert!(lower.contains("content-type: application/json"));
        assert!(lower.contains(&format!(
            "authorization: bearer {}",
            SECRET.to_ascii_lowercase()
        )));
        let body = first_body(&server);
        assert_eq!(body["query"], "device tree overlay");
        assert_eq!(body["count"], 5);
        assert!(
            body.get("need_content").is_none(),
            "page text is not asked for"
        );
        assert!(!raw.lines().next().unwrap_or_default().contains(SECRET));
    });
}

#[test]
fn recency_and_language_become_operators_in_the_query() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };
        let mut q = query();
        q.recency = Some(Recency::Week);
        q.lang = Some(Lang::Zh);

        service(&server).search(&io, &q).await.expect("results");

        let text = first_body(&server)["query"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(text.starts_with("device tree overlay "), "{text}");
        assert!(text.contains("lang:zh"), "{text}");
        let after = text.split("after:").nth(1).unwrap_or_default();
        assert_eq!(
            after.chars().take(10).filter(|c| *c == '-').count(),
            2,
            "{text}"
        );
    });
}

#[test]
fn an_empty_result_list_is_not_an_error() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, r#"{"results":[]}"#)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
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
fn json_without_a_results_list_is_a_bad_response() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, r#"{"error":"x"}"#)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert!(matches!(got, Err(WebError::BadResponse(_))), "{got:?}");
    });
}

#[test]
fn a_401_and_a_402_are_auth_and_are_not_retried() {
    for status in [401, 402] {
        run(async {
            let server = MockServer::start(vec![MockReply::status(status)]).await;
            let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
            let io = Io {
                egress: &policy,
                keys: &keys,
            };

            let got = service(&server).search(&io, &query()).await;

            assert_eq!(got.unwrap_err(), WebError::Auth, "{status}");
            assert_eq!(server.hits(), 1, "{status}");
        });
    }
}

#[test]
fn a_408_is_a_timeout_and_is_not_retried() {
    run(async {
        let server = MockServer::start(vec![MockReply::status(408)]).await;
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
        let io = Io {
            egress: &policy,
            keys: &keys,
        };

        let got = service(&server).search(&io, &query()).await;

        assert_eq!(got.unwrap_err(), WebError::Timeout);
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
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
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
fn a_missing_key_means_no_request() {
    run(async {
        let server = MockServer::start(vec![MockReply::json(200, FIXTURE)]).await;
        let (policy, keys) = (Policy(true), Keys(None));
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
        let (policy, keys) = (Policy(false), Keys(Some(SECRET)));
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
        let (policy, keys) = (Policy(true), Keys(Some(SECRET)));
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
        key_ref: "cred://search/deepseek".to_owned(),
    };

    let svc = SearchService::deepseek(&config).expect("service");

    assert_eq!(svc.target(), ("api.deepseek.com".to_owned(), 443));
}
