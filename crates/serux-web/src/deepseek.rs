//! DeepSeek Search API adapter (DESIGN.md 4.10.4). `POST /v1/tools/search` on a
//! fixed address, JSON body, `Authorization: Bearer`. The API has no recency or
//! language fields: both are operators inside `query` (`after:`, `lang:`).
//! Request and response shapes are from DeepSeek's API guide (read 2026-11-23).

use reqwest::Url;
use serde::Deserialize;
use serde_json::json;

use crate::http::{Call, Http, KeyHeader};
use crate::search::{Lang, Recency, SearchHit, SearchQuery, SearchResults};
use crate::search::{MAX_RESPONSE_BYTES, WEB_SEARCH_RESULT_BYTES};
use crate::{Io, WebError};

/// The fixed address the whitelist holds for this service.
pub(crate) const BASE_URL: &str = "https://api.deepseek.com";
const PATH: &str = "/v1/tools/search";
/// The API rejects a `query` longer than this many characters.
const MAX_QUERY_CHARS: usize = 128;
const SECS_PER_DAY: u64 = 86_400;

#[derive(Debug, Clone)]
pub struct Deepseek {
    url: Url,
    key_ref: String,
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
    snippet: Option<String>,
}

impl Deepseek {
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
        let text = build_query(q, today());
        // `need_content` is left out on purpose: the page text is read through
        // `web_fetch`, which has its own gate.
        let body = json!({ "query": text, "count": q.count.clamp(1, 50) }).to_string();
        let call = Call {
            url: &self.url,
            body: Some(body.as_bytes()),
            key_ref: Some(&self.key_ref),
            key_header: KeyHeader::Bearer,
        };
        let answer = self.http.send(io, &call, MAX_RESPONSE_BYTES).await?;
        parse(&answer, q.count)
    }
}

/// The user's query plus the operators for recency and language. When the whole
/// is longer than the API accepts, `lang:` goes first and then `after:`; the
/// query text itself is never cut.
fn build_query(q: &SearchQuery, today: Ymd) -> String {
    let after = q
        .recency
        .map(|r| format!("after:{}", today.minus_days(days_back(r))));
    let lang = q.lang.map(|l| format!("lang:{}", lang_code(l)));
    for extras in [[&after, &lang], [&after, &None], [&None, &None]] {
        let mut text = q.query.clone();
        for extra in extras.into_iter().flatten() {
            text.push(' ');
            text.push_str(extra);
        }
        if text.chars().count() <= MAX_QUERY_CHARS {
            return text;
        }
    }
    q.query.clone()
}

fn days_back(recency: Recency) -> i64 {
    match recency {
        Recency::Day => 1,
        Recency::Week => 7,
        Recency::Month => 30,
        Recency::Year => 365,
    }
}

fn lang_code(lang: Lang) -> &'static str {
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
                snippet: r.snippet.unwrap_or_default(),
            })
        })
        .collect();
    Ok(SearchResults::from_raw(
        hits,
        count,
        WEB_SEARCH_RESULT_BYTES,
    ))
}

/// A calendar date, UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ymd {
    days: i64,
}

impl Ymd {
    fn from_unix_days(days: i64) -> Self {
        Self { days }
    }

    fn minus_days(self, n: i64) -> Self {
        Self {
            days: self.days - n,
        }
    }
}

impl std::fmt::Display for Ymd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (y, m, d) = civil_from_days(self.days);
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

fn today() -> Ymd {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ymd::from_unix_days((secs / SECS_PER_DAY) as i64)
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str, recency: Option<Recency>, lang: Option<Lang>) -> SearchQuery {
        SearchQuery {
            query: text.to_owned(),
            count: 5,
            recency,
            lang,
        }
    }

    /// 2026-11-23.
    const DAY: i64 = 20_780;

    #[test]
    fn days_since_the_epoch_become_calendar_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(59), (1970, 3, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        // 2024 is a leap year (366 days), 2025 is not (365).
        assert_eq!(civil_from_days(19_723 + 366 + 365), (2026, 1, 1));
        assert_eq!(civil_from_days(DAY), (2026, 11, 23));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn recency_becomes_an_after_date() {
        let today = Ymd::from_unix_days(DAY);
        let cases = [
            (Recency::Day, "after:2026-11-22"),
            (Recency::Week, "after:2026-11-16"),
            (Recency::Month, "after:2026-10-24"),
            (Recency::Year, "after:2025-11-23"),
        ];
        for (recency, want) in cases {
            let got = build_query(&query("q", Some(recency), None), today);
            assert_eq!(got, format!("q {want}"), "{recency:?}");
        }
    }

    #[test]
    fn language_becomes_a_lang_operator_after_the_date() {
        let today = Ymd::from_unix_days(DAY);

        let got = build_query(&query("q", Some(Recency::Week), Some(Lang::Zh)), today);

        assert_eq!(got, "q after:2026-11-16 lang:zh");
    }

    #[test]
    fn a_query_with_no_filters_is_sent_as_it_is() {
        let today = Ymd::from_unix_days(DAY);

        assert_eq!(build_query(&query("a b", None, None), today), "a b");
    }

    #[test]
    fn operators_are_dropped_in_order_when_the_query_would_be_too_long() {
        let today = Ymd::from_unix_days(DAY);
        let full = Some(Recency::Week);

        let room_for_after = "x".repeat(128 - " after:2026-11-16".len());
        let got = build_query(&query(&room_for_after, full, Some(Lang::Zh)), today);
        assert_eq!(got, format!("{room_for_after} after:2026-11-16"));

        let no_room = "x".repeat(120);
        let got = build_query(&query(&no_room, full, Some(Lang::Zh)), today);
        assert_eq!(got, no_room);
    }

    #[test]
    fn the_length_limit_counts_characters_not_bytes() {
        let today = Ymd::from_unix_days(DAY);
        let text = "\u{4e2d}".repeat(100);

        let got = build_query(&query(&text, None, Some(Lang::Zh)), today);

        assert_eq!(got, format!("{text} lang:zh"));
    }
}
