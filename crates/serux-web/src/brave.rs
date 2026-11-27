//! Brave Search adapter (DESIGN.md 4.10.4). `GET /res/v1/web/search` on a fixed
//! address, key in `X-Subscription-Token`. Request and response shapes are from
//! Brave's API documentation (read 2026-11-23).

use reqwest::Url;
use serde::Deserialize;

use crate::http::{Call, Http, KeyHeader};
use crate::search::{Lang, Recency, SearchHit, SearchQuery, SearchResults};
use crate::search::{MAX_RESPONSE_BYTES, WEB_SEARCH_RESULT_BYTES};
use crate::{Io, WebError};

/// The fixed address the whitelist holds for this service.
pub(crate) const BASE_URL: &str = "https://api.search.brave.com";
const PATH: &str = "/res/v1/web/search";
/// Brave allows up to 20 per page; the tool never asks for more than 10.
const MAX_COUNT: usize = 20;

#[derive(Debug, Clone)]
pub struct Brave {
    url: Url,
    key_ref: String,
    http: Http,
}

#[derive(Deserialize)]
struct Page {
    web: Option<Web>,
}

#[derive(Deserialize)]
struct Web {
    results: Option<Vec<Raw>>,
}

#[derive(Deserialize)]
struct Raw {
    title: Option<String>,
    url: Option<String>,
    description: Option<String>,
}

impl Brave {
    pub(crate) fn new(base_url: &str, key_ref: &str, http: Http) -> Result<Self, WebError> {
        let mut url =
            Url::parse(base_url).map_err(|_| WebError::BadConfig("base url is not a url"))?;
        url.set_path(PATH);
        if key_ref.trim().is_empty() {
            return Err(WebError::BadConfig("this service needs a key"));
        }
        Ok(Self {
            url,
            key_ref: key_ref.to_owned(),
            http,
        })
    }

    pub(crate) fn via_proxy(&self) -> bool {
        self.http.via_proxy()
    }

    pub(crate) fn target(&self) -> (String, u16) {
        (
            self.url.host_str().unwrap_or_default().to_owned(),
            self.url.port_or_known_default().unwrap_or(0),
        )
    }

    pub(crate) async fn search(
        &self,
        io: &Io<'_>,
        q: &SearchQuery,
    ) -> Result<SearchResults, WebError> {
        let url = self.request_url(q);
        let call = Call {
            url: &url,
            body: None,
            key_ref: Some(&self.key_ref),
            key_header: KeyHeader::SubscriptionToken,
        };
        let body = self.http.send(io, &call, MAX_RESPONSE_BYTES).await?;
        parse(&body, q.count)
    }

    fn request_url(&self, q: &SearchQuery) -> Url {
        let mut url = self.url.clone();
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", &q.query);
            pairs.append_pair("count", &q.count.clamp(1, MAX_COUNT).to_string());
            if let Some(recency) = q.recency {
                pairs.append_pair("freshness", freshness(recency));
            }
            if let Some(lang) = q.lang {
                pairs.append_pair("search_lang", search_lang(lang));
            }
        }
        url
    }
}

fn freshness(recency: Recency) -> &'static str {
    match recency {
        Recency::Day => "pd",
        Recency::Week => "pw",
        Recency::Month => "pm",
        Recency::Year => "py",
    }
}

/// Brave's code for Simplified Chinese is `zh-hans`, not `zh`.
fn search_lang(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => "zh-hans",
        Lang::En => "en",
    }
}

fn parse(body: &[u8], count: usize) -> Result<SearchResults, WebError> {
    let page: Page = serde_json::from_slice(body)
        .map_err(|_| WebError::BadResponse("the answer is not json"))?;
    // A query with no hits comes back without a `web` object.
    let raw = page.web.and_then(|w| w.results).unwrap_or_default();
    let hits = raw
        .into_iter()
        .filter_map(|r| {
            Some(SearchHit {
                title: r.title.unwrap_or_default(),
                url: r.url?,
                snippet: r.description.unwrap_or_default(),
            })
        })
        .collect();
    Ok(SearchResults::from_raw(
        hits,
        count,
        WEB_SEARCH_RESULT_BYTES,
    ))
}
