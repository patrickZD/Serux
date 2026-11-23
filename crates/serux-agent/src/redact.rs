//! Text redaction before anything leaves for a model endpoint (DESIGN.md section 4.11,
//! ADR-0014, RL-08). Implements `serux_llm::Redactor`.
//!
//! Matching is structural only (key names, header names, PEM boundaries, URL
//! syntax, fixed prefixes). It never looks at entropy.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex};

use serux_llm::{RedactError, Redactor};
use zeroize::Zeroizing;

mod rules;
use rules::{Kind, Span};
#[cfg(test)]
mod tests;
pub mod web;
mod web_rules;
#[cfg(test)]
mod web_tests;

/// Built-in rule categories, in match priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Credential,
    PrivateKey,
    AuthHeader,
    UrlPassword,
    SensitiveKey,
    KnownToken,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::Credential,
        Category::PrivateKey,
        Category::AuthHeader,
        Category::UrlPassword,
        Category::SensitiveKey,
        Category::KnownToken,
    ];

    /// Name used in the `<REDACTED:name>` placeholder.
    pub fn label(self) -> &'static str {
        match self {
            Category::Credential => "credential",
            Category::PrivateKey => "private_key",
            Category::AuthHeader => "auth_header",
            Category::UrlPassword => "url_password",
            Category::SensitiveKey => "sensitive_key",
            Category::KnownToken => "known_token",
        }
    }

    /// DESIGN.md section 4.11: credential matching and private-key blocks stay on.
    pub fn can_disable(self) -> bool {
        !matches!(self, Category::Credential | Category::PrivateKey)
    }
}

/// Per-device redaction settings.
#[derive(Debug, Clone, Default)]
pub struct RedactorConfig {
    /// Categories the FAE switched off for this device.
    pub disabled: BTreeSet<Category>,
    /// Words that must not leave (project codes, customer names).
    pub custom_words: Vec<String>,
}

/// Session-wide mapping from custom words to `<CUSTOM_n>`. The caller holds it
/// so numbering stays stable across turns.
#[derive(Debug, Default)]
pub struct CustomMap {
    words: Mutex<Vec<String>>,
}

impl CustomMap {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Words in placeholder order: index 0 is `<CUSTOM_1>`.
    pub fn words(&self) -> Vec<String> {
        self.lock().clone()
    }

    /// Placeholder number (1-based) for a normalized word, assigned on first use.
    fn number_for(&self, word: &str) -> usize {
        let mut words = self.lock();
        match words.iter().position(|w| w == word) {
            Some(index) => index + 1,
            None => {
                words.push(word.to_string());
                words.len()
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        // A poisoned lock only means another thread panicked mid-push; the list
        // itself is still a valid Vec.
        self.words.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Hit counts per category for one `redact` call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedactStats {
    builtin: [usize; 6],
    custom: usize,
}

impl RedactStats {
    pub fn count(&self, category: Category) -> usize {
        self.builtin[category as usize]
    }

    pub fn custom(&self) -> usize {
        self.custom
    }

    pub fn total(&self) -> usize {
        self.builtin.iter().sum::<usize>() + self.custom
    }
}

/// What one pass of the pipeline produced.
struct Redacted {
    text: String,
    stats: RedactStats,
    /// The byte ranges of the original that were replaced.
    ranges: Vec<(usize, usize)>,
}

/// The redactor. Credential values are zeroed when it is dropped.
pub struct TextRedactor {
    secrets: Vec<Zeroizing<String>>,
    config: RedactorConfig,
    map: Arc<CustomMap>,
    /// Lowercased, deduplicated, non-blank custom words.
    words: Vec<String>,
    #[cfg(any(test, feature = "testing"))]
    fault: Option<FaultSwitch>,
}

impl fmt::Debug for TextRedactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TextRedactor { .. }")
    }
}

/// Test-only switch that makes every `redact` call fail (AC-71).
#[cfg(any(test, feature = "testing"))]
#[derive(Debug, Clone, Default)]
pub struct FaultSwitch(Arc<std::sync::atomic::AtomicBool>);

#[cfg(any(test, feature = "testing"))]
impl FaultSwitch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&self, on: bool) {
        self.0.store(on, std::sync::atomic::Ordering::SeqCst);
    }

    fn is_set(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A rejected configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub Category);

impl TextRedactor {
    /// Rejects a config that switches off a category that cannot be switched off.
    pub fn new(
        secrets: Vec<Zeroizing<String>>,
        config: RedactorConfig,
        map: Arc<CustomMap>,
    ) -> Result<Self, ConfigError> {
        if let Some(bad) = config.disabled.iter().find(|c| !c.can_disable()) {
            return Err(ConfigError(*bad));
        }
        let words = normalize_words(&config.custom_words);
        Ok(Self {
            secrets,
            config,
            map,
            words,
            #[cfg(any(test, feature = "testing"))]
            fault: None,
        })
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn with_fault(mut self, switch: FaultSwitch) -> Self {
        self.fault = Some(switch);
        self
    }

    /// Redacts `raw` and reports what was replaced.
    pub fn redact_with_stats(&self, raw: &str) -> Result<(String, RedactStats), RedactError> {
        let done = self.redact_spans(raw, Vec::new())?;
        Ok((done.text, done.stats))
    }

    /// The pipeline with `extra` spans added before they are merged: the web tier
    /// uses it, so the ordinary categories, the fault switch and the numbering of
    /// custom words are the same ones. Also returns the original ranges that were
    /// replaced, for the share-of-text rule.
    fn redact_spans(&self, raw: &str, extra: Vec<Span>) -> Result<Redacted, RedactError> {
        #[cfg(any(test, feature = "testing"))]
        if self.fault.as_ref().is_some_and(FaultSwitch::is_set) {
            return Err(RedactError("injected fault".into()));
        }
        let mut spans = self.find_all(raw);
        spans.extend(extra);
        let groups = merge(spans);
        let mut stats = RedactStats::default();
        let mut out = String::with_capacity(raw.len());
        let mut pos = 0;
        for group in &groups {
            out.push_str(&raw[pos..group.start]);
            self.push_placeholder(&mut out, group.kind, &mut stats);
            pos = group.end;
        }
        out.push_str(&raw[pos..]);
        let ranges = groups.iter().map(|g| (g.start, g.end)).collect();
        Ok(Redacted {
            text: out,
            stats,
            ranges,
        })
    }

    fn find_all(&self, raw: &str) -> Vec<Span> {
        let mut spans = rules::find_exact(raw, &self.secrets);
        let finders: [(Category, Finder); 5] = [
            (Category::PrivateKey, rules::find_private_keys),
            (Category::AuthHeader, rules::find_auth_headers),
            (Category::UrlPassword, rules::find_url_passwords),
            (Category::SensitiveKey, rules::find_sensitive_values),
            (Category::KnownToken, rules::find_known_tokens),
        ];
        for (category, find) in finders {
            if !self.config.disabled.contains(&category) {
                spans.extend(find(raw));
            }
        }
        spans.extend(rules::find_custom(raw, &self.words));
        spans
    }

    fn push_placeholder(&self, out: &mut String, kind: Kind, stats: &mut RedactStats) {
        match kind {
            Kind::Builtin(category) => {
                stats.builtin[category as usize] += 1;
                out.push_str("<REDACTED:");
                out.push_str(category.label());
                out.push('>');
            }
            Kind::Web(kind) => out.push_str(kind.placeholder()),
            Kind::Custom(index) => {
                stats.custom += 1;
                let number = self.map.number_for(&self.words[index]);
                out.push_str(&format!("<CUSTOM_{number}>"));
            }
        }
    }
}

fn normalize_words(words: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in words {
        let word = word.trim().to_ascii_lowercase();
        if !word.is_empty() && !out.contains(&word) {
            out.push(word);
        }
    }
    out
}

/// A matcher over the whole text.
type Finder = fn(&str) -> Vec<Span>;

/// Sorts spans and merges overlapping ones. The merged range covers every
/// member, so nothing of a lower-priority hit leaks past a higher one; the
/// placeholder comes from the highest-priority member.
fn merge(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then(a.kind.priority().cmp(&b.kind.priority()))
            .then(b.end.cmp(&a.end))
    });
    let mut out: Vec<Span> = Vec::new();
    for span in spans {
        match out.last_mut() {
            Some(last) if span.start < last.end => {
                last.end = last.end.max(span.end);
                if span.kind.priority() < last.kind.priority() {
                    last.kind = span.kind;
                }
            }
            _ => out.push(span),
        }
    }
    out
}

impl Redactor for TextRedactor {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        self.redact_with_stats(raw).map(|(text, _)| text)
    }
}

/// Prefix of `RedactError` text for a failed vault read.
const VAULT_PREFIX: &str = "vault: ";

/// Application-layer hook that reads credentials from the vault.
pub trait RedactorSource {
    /// Blocking read of this device's credential values and all endpoint keys.
    /// The error text must not contain credential values.
    fn load_secrets(&self) -> Result<Vec<Zeroizing<String>>, String>;
}

/// Builds the redactor for one turn. A vault failure becomes a vault error so
/// the caller does not send (RL-08).
pub fn build_redactor(
    source: &dyn RedactorSource,
    config: RedactorConfig,
    map: Arc<CustomMap>,
) -> Result<TextRedactor, RedactError> {
    let secrets = source
        .load_secrets()
        .map_err(|why| RedactError(format!("{VAULT_PREFIX}{why}")))?;
    // A bad config is a caller bug; it also means no send.
    TextRedactor::new(secrets, config, map)
        .map_err(|e| RedactError(format!("config: {:?} cannot be switched off", e.0)))
}

/// True when the error came from a failed vault read.
pub fn is_vault_error(error: &RedactError) -> bool {
    error.0.starts_with(VAULT_PREFIX)
}
