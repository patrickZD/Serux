//! SearXNG adapter (DESIGN.md 4.10.4). `GET {base}/search?q=...&format=json`.
//! The instance must have the `json` format enabled; when it does not, it
//! answers 403, which reads as `Auth`.

use reqwest::Url;
use serde::Deserialize;

use crate::http::{Call, Http, KeyHeader};
use crate::search::{Lang, Recency, WEB_SEARCH_RESULT_BYTES};
use crate::search::{SearchHit, SearchQuery, SearchResults, SearxngConfig, MAX_RESPONSE_BYTES};
use crate::{Io, WebError};

#[derive(Debug, Clone)]
pub struct Searxng {
    base: Url,
    key_ref: Option<String>,
    http: Http,
}

#[derive(Deserialize)]
struct Page {
    results: Option<Vec<Raw>>,
}

#[derive(Deserialize)]
struct Raw {
    title: Option<String>,
    url: Option<String>,
    content: Option<String>,
}

impl Searxng {
    pub(crate) fn new(config: &SearxngConfig, http: Http) -> Result<Self, WebError> {
        let base = Url::parse(&config.base_url)
            .map_err(|_| WebError::BadConfig("base url is not a url"))?;
        let clean = base.query().is_none()
            && base.fragment().is_none()
            && base.username().is_empty()
            && base.password().is_none()
            && base.host_str().is_some();
        let scheme_ok = base.scheme() == "https" || (base.scheme() == "http" && is_loopback(&base));
        if !clean || !scheme_ok {
            return Err(WebError::BadConfig(
                "base url must be https, or http on loopback",
            ));
        }
        Ok(Self {
            base,
            key_ref: config.key_ref.clone(),
            http,
        })
    }

    pub(crate) fn via_proxy(&self) -> bool {
        self.http.via_proxy()
    }

    pub(crate) fn target(&self) -> (String, u16) {
        let host = self
            .base
            .host_str()
            .map(|h| h.trim_start_matches('[').trim_end_matches(']').to_owned())
            .unwrap_or_default();
        (host, self.base.port_or_known_default().unwrap_or(0))
    }

    pub(crate) async fn search(
        &self,
        io: &Io<'_>,
        q: &SearchQuery,
    ) -> Result<SearchResults, WebError> {
        let url = self.request_url(q)?;
        let call = Call {
            url: &url,
            body: None,
            key_ref: self.key_ref.as_deref(),
            key_header: KeyHeader::Bearer,
        };
        let body = self.http.send(io, &call, MAX_RESPONSE_BYTES).await?;
        parse(&body, q.count)
    }

    fn request_url(&self, q: &SearchQuery) -> Result<Url, WebError> {
        let mut url = self.base.clone();
        let path = format!("{}/search", url.path().trim_end_matches('/'));
        url.set_path(&path);
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("q", &q.query);
            pairs.append_pair("format", "json");
            if let Some(range) = q.recency {
                pairs.append_pair("time_range", time_range(range));
            }
            if let Some(lang) = q.lang {
                pairs.append_pair("language", language(lang));
            }
        }
        Ok(url)
    }
}

fn time_range(recency: Recency) -> &'static str {
    match recency {
        Recency::Day => "day",
        Recency::Week => "week",
        Recency::Month => "month",
        Recency::Year => "year",
    }
}

fn language(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => "zh",
        Lang::En => "en",
    }
}

fn parse(body: &[u8], count: usize) -> Result<SearchResults, WebError> {
    let page: Page = serde_json::from_slice(body)
        .map_err(|_| WebError::BadResponse("the answer is not json"))?;
    let raw = page
        .results
        .ok_or(WebError::BadResponse("the answer has no results list"))?;
    let hits = raw
        .into_iter()
        .filter_map(|r| {
            Some(SearchHit {
                title: r.title.unwrap_or_default(),
                url: r.url?,
                snippet: r.content.unwrap_or_default(),
            })
        })
        .collect();
    Ok(SearchResults::from_raw(
        hits,
        count,
        WEB_SEARCH_RESULT_BYTES,
    ))
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}
