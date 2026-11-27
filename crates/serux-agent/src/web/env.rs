//! What the web tools need from the app (DESIGN.md 4.9.14). `serux-agent` makes
//! no connection itself: the app implements [`WebBackend`] over `serux-web`'s
//! search service and fetcher, with `serux-network::check` as the egress gate.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serux_llm::Redactor;
use serux_web::{Fetched, SearchQuery, SearchResults, WebError};

use super::gate::Consent;
use crate::redact::web::WebRedactor;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The events the web tools write (DESIGN.md 4.9.14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebEventKind {
    Consent,
    Search,
    Fetch,
}

/// The event could not be written. Nothing is sent then (RL-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuditFailed;

/// Where the web events go: the conversation's `events.jsonl`. A payload never
/// holds a key or text that was not redacted.
pub trait WebAudit: Send + Sync {
    fn record(&self, kind: WebEventKind, payload: serde_json::Value) -> Result<(), AuditFailed>;
}

/// For a rig that has no log. The app always sets a real one.
struct NoAudit;

impl WebAudit for NoAudit {
    fn record(&self, _: WebEventKind, _: serde_json::Value) -> Result<(), AuditFailed> {
        Ok(())
    }
}

/// The requests themselves. Both take text that is already redacted.
pub trait WebBackend: Send + Sync {
    fn search<'a>(
        &'a self,
        query: &'a SearchQuery,
    ) -> BoxFuture<'a, Result<SearchResults, WebError>>;
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<Fetched, WebError>>;

    /// Whether a search goes through the user's proxy. Written to the audit event
    /// as `via_proxy` (ADR-0052 P7).
    fn search_via_proxy(&self) -> bool {
        false
    }

    /// Whether reading `url` goes through the user's proxy.
    fn fetch_via_proxy(&self, _url: &str) -> bool {
        false
    }
}

/// The settings a turn works with, read from `search.toml` and the profile when
/// the turn begins (DESIGN.md 4.10.4).
#[derive(Debug, Clone)]
pub struct WebSettings {
    /// The service `web_search` uses: `SearchConfig::default_provider`.
    pub provider_id: String,
    pub provider_name: String,
    /// Ids of every enabled service.
    pub enabled_providers: Vec<String>,
    pub allowed_domains: Vec<String>,
    /// For `provider_id`, on this device or in this conversation.
    pub consent: Consent,
    /// A device is attached to the conversation: consent is per device. Without
    /// one it is per conversation (DESIGN.md 4.9.14).
    pub has_device: bool,
}

/// What this turn has used. Shared by every answer of the turn, so the limits
/// hold across the calls of a whole turn.
#[derive(Debug, Default)]
pub struct WebTurn {
    searches: AtomicU32,
    fetches: AtomicU32,
    /// Domains the person allowed "this time" and refused, and the answer to
    /// the first-use question, all for this turn only.
    allowed_once: Mutex<Vec<String>>,
    /// Allowed for good this turn (and written to `allowed_domains` by the app).
    added: Mutex<Vec<String>>,
    denied: Mutex<Vec<String>>,
    consent: Mutex<Option<Consent>>,
}

impl WebTurn {
    pub fn searches(&self) -> u32 {
        self.searches.load(Ordering::SeqCst)
    }

    pub fn fetches(&self) -> u32 {
        self.fetches.load(Ordering::SeqCst)
    }

    /// Every domain allowed this turn, by either answer.
    pub fn allowed_once(&self) -> Vec<String> {
        let mut all = lock(&self.allowed_once).clone();
        all.extend(lock(&self.added).iter().cloned());
        all
    }

    /// Whether `domain` was allowed for good in this turn.
    pub fn was_added(&self, domain: &str) -> bool {
        lock(&self.added).iter().any(|d| d == domain)
    }

    pub fn denied(&self) -> Vec<String> {
        lock(&self.denied).clone()
    }

    /// What the person answered to the first-use question this turn, if asked.
    pub fn consent(&self) -> Option<Consent> {
        *lock(&self.consent)
    }

    pub fn allow_once(&self, domain: &str) {
        lock(&self.allowed_once).push(domain.to_owned());
    }

    pub fn allow_added(&self, domain: &str) {
        lock(&self.added).push(domain.to_owned());
    }

    pub fn deny(&self, domain: &str) {
        lock(&self.denied).push(domain.to_owned());
    }

    pub fn set_consent(&self, consent: Consent) {
        *lock(&self.consent) = Some(consent);
    }

    pub(super) fn count_search(&self) {
        self.searches.fetch_add(1, Ordering::SeqCst);
    }

    pub(super) fn count_fetch(&self) {
        self.fetches.fetch_add(1, Ordering::SeqCst);
    }
}

/// A poisoned lock still holds a plain list: use it.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Everything one answer's web calls need. Cheap to clone.
#[derive(Clone)]
pub struct WebEnv {
    settings: Arc<WebSettings>,
    backend: Arc<dyn WebBackend>,
    redactor: Arc<WebRedactor>,
    seal: Arc<dyn Redactor + Send + Sync>,
    turn: Arc<WebTurn>,
    cancel: Arc<AtomicBool>,
    audit: Arc<dyn WebAudit>,
}

impl WebEnv {
    /// `redactor` is the web tier for queries and addresses, `seal` the turn's
    /// ordinary redactor that every result passes once more.
    pub fn new(
        settings: WebSettings,
        backend: Arc<dyn WebBackend>,
        redactor: Arc<WebRedactor>,
        seal: Arc<dyn Redactor + Send + Sync>,
        turn: Arc<WebTurn>,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            settings: Arc::new(settings),
            backend,
            redactor,
            seal,
            turn,
            cancel,
            audit: Arc::new(NoAudit),
        }
    }

    /// Where the events go. Without this a rig writes none.
    pub fn with_audit(mut self, audit: Arc<dyn WebAudit>) -> Self {
        self.audit = audit;
        self
    }

    pub fn audit(&self) -> &dyn WebAudit {
        &*self.audit
    }

    pub fn settings(&self) -> &WebSettings {
        &self.settings
    }

    pub fn backend(&self) -> &dyn WebBackend {
        &*self.backend
    }

    pub fn redactor(&self) -> &WebRedactor {
        &self.redactor
    }

    pub fn seal(&self) -> &(dyn Redactor + Send + Sync) {
        &*self.seal
    }

    pub fn turn(&self) -> &WebTurn {
        &self.turn
    }

    /// The turn's stop flag; set means no request starts.
    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }
}
