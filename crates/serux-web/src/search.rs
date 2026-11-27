//! Search types shared by every service, and the dispatch enum
//! (DESIGN.md 4.10.4, 4.9.14). No trait object: `SearchService` is an enum, so
//! each service is a visible variant.

use crate::http::{Http, Options};
use crate::{brave, deepseek, searxng, Io, WebError};

/// `<WEB_SEARCH_RESULT_BYTES>`: the whole result of one search (DESIGN.md 4.9.14).
pub const WEB_SEARCH_RESULT_BYTES: usize = 6 * 1024;
const TITLE_MAX_CHARS: usize = 150;
const SNIPPET_MAX_CHARS: usize = 400;
/// A response bigger than this is not a search result page.
pub(crate) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recency {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Zh,
    En,
}

/// What the model asked for, already validated by the tool layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// Redacted text (DESIGN.md 4.9.14); this crate sends it as it is.
    pub query: String,
    /// 1 to 10.
    pub count: usize,
    pub recency: Option<Recency>,
    pub lang: Option<Lang>,
}

/// One result. `title` and `snippet` are cut to their limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchResults {
    pub hits: Vec<SearchHit>,
    /// Hits dropped to stay inside `WEB_SEARCH_RESULT_BYTES`.
    pub dropped: usize,
}

impl SearchResults {
    /// Cut every hit to its limits, keep at most `count`, and drop trailing
    /// hits until the whole fits in `budget` bytes.
    pub(crate) fn from_raw(raw: Vec<SearchHit>, count: usize, budget: usize) -> Self {
        let mut hits: Vec<SearchHit> = raw
            .into_iter()
            .filter(|h| !h.url.trim().is_empty())
            .take(count)
            .map(|h| SearchHit {
                title: cut_chars(h.title.trim(), TITLE_MAX_CHARS),
                url: h.url.trim().to_owned(),
                snippet: cut_chars(h.snippet.trim(), SNIPPET_MAX_CHARS),
            })
            .collect();
        let before = hits.len();
        while !hits.is_empty() && total_bytes(&hits) > budget {
            hits.pop();
        }
        Self {
            dropped: before - hits.len(),
            hits,
        }
    }
}

fn total_bytes(hits: &[SearchHit]) -> usize {
    hits.iter()
        .map(|h| h.title.len() + h.url.len() + h.snippet.len())
        .sum()
}

/// At most `max` characters, never splitting one; a cut ends in an ellipsis.
fn cut_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// A self-hosted SearXNG instance (DESIGN.md 4.10.4).
#[derive(Debug, Clone)]
pub struct SearxngConfig {
    /// `https://...`, or `http://` on loopback.
    pub base_url: String,
    /// `cred://search/<id>`, or none for an instance that needs no key.
    pub key_ref: Option<String>,
}

/// A service at a fixed address that always needs a key (`deepseek`, `brave`).
#[derive(Debug, Clone)]
pub struct KeyedConfig {
    /// `cred://search/<id>`.
    pub key_ref: String,
}

/// A configured search service. One variant per `kind`.
#[derive(Debug, Clone)]
pub enum SearchService {
    Searxng(searxng::Searxng),
    Deepseek(deepseek::Deepseek),
    Brave(brave::Brave),
}

impl SearchService {
    pub fn searxng(config: &SearxngConfig) -> Result<Self, WebError> {
        let http = Http::new(&Options::default())?;
        Ok(Self::Searxng(searxng::Searxng::new(config, http)?))
    }

    /// Same, with timeouts and the retry wait chosen by the caller (tests).
    pub fn searxng_with(config: &SearxngConfig, options: &Options) -> Result<Self, WebError> {
        let http = Http::new(options)?;
        Ok(Self::Searxng(searxng::Searxng::new(config, http)?))
    }

    /// DeepSeek Search API at `api.deepseek.com:443`.
    pub fn deepseek(config: &KeyedConfig) -> Result<Self, WebError> {
        Self::deepseek_with(config, &Options::default())
    }

    /// Same, with the options of the caller (the proxy, or test timeouts).
    pub fn deepseek_with(config: &KeyedConfig, options: &Options) -> Result<Self, WebError> {
        Self::deepseek_at(deepseek::BASE_URL, config, options)
    }

    /// Brave Search API at `api.search.brave.com:443`.
    pub fn brave(config: &KeyedConfig) -> Result<Self, WebError> {
        Self::brave_with(config, &Options::default())
    }

    /// Same, with the options of the caller (the proxy, or test timeouts).
    pub fn brave_with(config: &KeyedConfig, options: &Options) -> Result<Self, WebError> {
        Self::brave_at(brave::BASE_URL, config, options)
    }

    /// `deepseek` at another address. Only tests use it: the app always calls
    /// [`SearchService::deepseek`], and the egress check sees whatever host this
    /// is given.
    #[doc(hidden)]
    pub fn deepseek_at(
        base_url: &str,
        config: &KeyedConfig,
        options: &Options,
    ) -> Result<Self, WebError> {
        let http = Http::new(options)?;
        Ok(Self::Deepseek(deepseek::Deepseek::new(
            base_url,
            &config.key_ref,
            http,
        )?))
    }

    /// `brave` at another address. Only tests use it, like `deepseek_at`.
    #[doc(hidden)]
    pub fn brave_at(
        base_url: &str,
        config: &KeyedConfig,
        options: &Options,
    ) -> Result<Self, WebError> {
        let http = Http::new(options)?;
        Ok(Self::Brave(brave::Brave::new(
            base_url,
            &config.key_ref,
            http,
        )?))
    }

    /// The `host:port` this service connects to, for the egress whitelist.
    pub fn target(&self) -> (String, u16) {
        match self {
            Self::Searxng(s) => s.target(),
            Self::Deepseek(s) => s.target(),
            Self::Brave(s) => s.target(),
        }
    }

    /// Whether a request of this service goes through the user's proxy.
    pub fn via_proxy(&self) -> bool {
        match self {
            Self::Searxng(s) => s.via_proxy(),
            Self::Deepseek(s) => s.via_proxy(),
            Self::Brave(s) => s.via_proxy(),
        }
    }

    pub async fn search(&self, io: &Io<'_>, q: &SearchQuery) -> Result<SearchResults, WebError> {
        match self {
            Self::Searxng(s) => s.search(io, q).await,
            Self::Deepseek(s) => s.search(io, q).await,
            Self::Brave(s) => s.search(io, q).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(n: usize) -> SearchHit {
        SearchHit {
            title: format!("title {n}"),
            url: format!("https://example.test/{n}"),
            snippet: format!("snippet {n}"),
        }
    }

    #[test]
    fn a_title_and_a_snippet_are_cut_at_their_limits() {
        let long = SearchHit {
            title: "t".repeat(300),
            url: "https://example.test/a".to_owned(),
            snippet: "s".repeat(900),
        };

        let got = SearchResults::from_raw(vec![long], 5, usize::MAX);

        assert_eq!(got.hits[0].title.chars().count(), 150);
        assert!(got.hits[0].title.ends_with('\u{2026}'));
        assert_eq!(got.hits[0].snippet.chars().count(), 400);
    }

    #[test]
    fn a_text_at_the_limit_is_left_alone_and_one_over_is_cut() {
        assert_eq!(cut_chars(&"a".repeat(150), 150), "a".repeat(150));
        assert_eq!(cut_chars(&"a".repeat(151), 150).chars().count(), 150);
    }

    #[test]
    fn a_cut_never_splits_a_character() {
        let text = "\u{4e2d}".repeat(200);

        let cut = cut_chars(&text, 150);

        assert_eq!(cut.chars().count(), 150);
        assert!(cut.is_char_boundary(cut.len()));
        let emoji = "\u{1f600}".repeat(200);
        assert_eq!(cut_chars(&emoji, 150).chars().count(), 150);
    }

    #[test]
    fn no_more_than_count_hits_are_kept() {
        let raw: Vec<_> = (0..9).map(hit).collect();

        let got = SearchResults::from_raw(raw, 3, usize::MAX);

        assert_eq!(got.hits.len(), 3);
        assert_eq!(got.hits[0].title, "title 0");
        assert_eq!(got.dropped, 0);
    }

    #[test]
    fn trailing_hits_go_first_when_the_total_is_over_the_budget() {
        let raw: Vec<_> = (0..5).map(hit).collect();
        let one = total_bytes(&raw[..1]);

        let got = SearchResults::from_raw(raw, 5, one * 3);

        assert_eq!(got.hits.len(), 3);
        assert_eq!(got.hits[2].title, "title 2");
        assert_eq!(got.dropped, 2);
    }

    #[test]
    fn the_budget_is_exact_at_the_edge() {
        let raw: Vec<_> = (0..2).map(hit).collect();
        let both = total_bytes(&raw);

        assert_eq!(SearchResults::from_raw(raw.clone(), 5, both).hits.len(), 2);
        assert_eq!(
            SearchResults::from_raw(raw, 5, both - 1).hits.len(),
            1,
            "one byte under drops the last hit"
        );
    }

    #[test]
    fn a_hit_without_a_url_is_not_a_result() {
        let mut bad = hit(0);
        bad.url = "  ".to_owned();

        let got = SearchResults::from_raw(vec![bad, hit(1)], 5, usize::MAX);

        assert_eq!(got.hits.len(), 1);
        assert_eq!(got.hits[0].title, "title 1");
    }

    #[test]
    fn an_empty_answer_is_an_empty_result_and_not_an_error() {
        let got = SearchResults::from_raw(Vec::new(), 5, usize::MAX);

        assert!(got.hits.is_empty());
        assert_eq!(got.dropped, 0);
    }
}
