//! Checkpoint C1: the same three pages, answered in each service's own format,
//! come out as the same `SearchHit` list (DESIGN.md 4.10.4). No real service is
//! contacted.

mod common;

use std::time::Duration;

use common::{MockReply, MockServer};
use serux_web::{
    http_options, Egress, Io, KeyProvider, KeyedConfig, SearchHit, SearchQuery, SearchService,
    SearxngConfig, SecretKey,
};

const BRAVE: &str = include_str!("../../../tests/fixtures/web/brave-search.json");
const DEEPSEEK: &str = include_str!("../../../tests/fixtures/web/deepseek-search.json");

/// The three pages of both fixtures, in SearXNG's format.
const SEARXNG: &str = r#"{"results":[
  {"title":"Device Tree Overlays - Example Docs","url":"https://docs.example.test/dt-overlays",
   "content":"How a device tree overlay is applied at boot and at run time."},
  {"title":"Debugging overlay failures","url":"https://forum.example.test/t/overlay-fails",
   "content":"Common reasons an overlay is rejected by the kernel."},
  {"title":"dtc manual","url":"https://man.example.test/dtc",
   "content":"Compile and decompile device tree sources."}]}"#;

struct Open;

impl Egress for Open {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        true
    }
}

impl KeyProvider for Open {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        Some(SecretKey::new(b"test-key".to_vec()))
    }
}

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

fn query() -> SearchQuery {
    SearchQuery {
        query: "device tree overlay".to_owned(),
        count: 5,
        recency: None,
        lang: None,
    }
}

async fn hits_of(service: &SearchService) -> Vec<SearchHit> {
    let open = Open;
    let io = Io {
        egress: &open,
        keys: &open,
    };
    service.search(&io, &query()).await.expect("results").hits
}

#[test]
fn the_three_services_give_the_same_hits_for_the_same_pages() {
    run(async {
        let options = http_options(Duration::from_millis(20), 300);
        let keyed = KeyedConfig {
            key_ref: "cred://search/x".to_owned(),
        };
        let brave_server = MockServer::start(vec![MockReply::json(200, BRAVE)]).await;
        let deepseek_server = MockServer::start(vec![MockReply::json(200, DEEPSEEK)]).await;
        let searxng_server = MockServer::start(vec![MockReply::json(200, SEARXNG)]).await;
        let searxng_config = SearxngConfig {
            base_url: searxng_server.base_url(),
            key_ref: None,
        };

        let brave =
            SearchService::brave_at(&brave_server.base_url(), &keyed, &options).expect("brave");
        let deepseek = SearchService::deepseek_at(&deepseek_server.base_url(), &keyed, &options)
            .expect("deepseek");
        let searxng = SearchService::searxng_with(&searxng_config, &options).expect("searxng");

        let (b, d, s) = (
            hits_of(&brave).await,
            hits_of(&deepseek).await,
            hits_of(&searxng).await,
        );

        assert_eq!(b.len(), 3);
        assert_eq!(b, d, "brave and deepseek differ");
        assert_eq!(b, s, "brave and searxng differ");
    });
}
