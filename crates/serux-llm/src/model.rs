//! Provider-neutral message model (DESIGN.md section 4.10, ADR-0043 D-C, D-E).

use std::fmt;
use std::sync::Arc;

use serde_json::Value;

/// Redaction failed. The request that needed the text cannot be built (RL-08).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactError(pub String);

impl fmt::Display for RedactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "redaction failed: {}", self.0)
    }
}

impl std::error::Error for RedactError {}

/// Applies the redaction rules. Implemented by `serux-agent`.
pub trait Redactor {
    fn redact(&self, raw: &str) -> Result<String, RedactError>;

    /// Strip only credential-category values (passwords, tokens, private keys,
    /// known credential values). The default falls back to `redact` which is
    /// strictly more conservative. `serux-agent` overrides this to leave IP,
    /// hostname, serial number and customer name intact for PDF text
    /// (DESIGN.md 4.17.6, RL-08 exception).
    fn redact_credentials_only(&self, raw: &str) -> Result<String, RedactError> {
        self.redact(raw)
    }
}

/// Text that is allowed to leave for a model endpoint.
///
/// The only constructors take a [`Redactor`] or a `&'static str`, so an adapter
/// can never receive unredacted device text.
///
/// ```compile_fail
/// let _ = serux_llm::Redacted("raw device output".to_string());
/// ```
///
/// ```compile_fail
/// let _ = serux_llm::Redacted::from_string("raw device output".to_string());
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redacted(String);

impl Redacted {
    pub fn through(redactor: &dyn Redactor, raw: &str) -> Result<Self, RedactError> {
        redactor.redact(raw).map(Self)
    }

    /// Fixed text compiled into the program, such as the system prompt.
    pub fn fixed(text: &'static str) -> Self {
        Self(text.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A block the provider produced (signed thinking, compaction, fallback). It is
/// replayed byte for byte and cannot be built outside this crate.
///
/// ```compile_fail
/// let _ = serux_llm::Opaque { raw: serde_json::json!({}) };
/// ```
///
/// ```compile_fail
/// let _ = serux_llm::Opaque::from_response(serde_json::json!({}));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Opaque {
    raw: Value,
}

impl Opaque {
    #[allow(dead_code)] // Used by the Anthropic adapter (T49).
    pub(crate) fn from_response(raw: Value) -> Self {
        Self { raw }
    }

    pub fn raw(&self) -> &Value {
        &self.raw
    }

    /// Build a block in another crate's tests. Not compiled into a release.
    #[cfg(feature = "testing")]
    pub fn for_tests(raw: Value) -> Self {
        Self { raw }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

/// An image the person confirmed for one message (ADR-0063). The bytes are
/// base64 as the wire formats want them; they are not redacted, because an
/// image cannot be, and they never reach a record or a log (DESIGN.md 4.17.5).
#[derive(Clone, PartialEq, Eq)]
pub struct ImageBlock {
    /// The attachment token. Audit and record name the image by it.
    pub id: String,
    /// The base name the person saw on the card.
    pub name: String,
    pub media_type: String,
    /// The size of the image itself, not of `data`.
    pub bytes: u64,
    pub sha256: String,
    /// What the image counts for in the context budget, in tokens.
    pub tokens: u64,
    pub data: Arc<str>,
}

impl fmt::Debug for ImageBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ImageBlock({}, {} bytes)", self.media_type, self.bytes)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ContentBlock {
    Text(Redacted),
    Image(ImageBlock),
    ToolCall {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        content: Redacted,
        is_error: bool,
    },
    Opaque(Opaque),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WireMessage {
    pub role: Role,
    pub blocks: Vec<ContentBlock>,
}

/// Append-only wire history. There is no way to edit or reorder: prompt caching
/// depends on a stable prefix and signed thinking blocks must not change.
#[derive(Debug, Default, Clone)]
pub struct History {
    messages: Vec<Arc<WireMessage>>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, message: WireMessage) {
        self.messages.push(Arc::new(message));
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Cheap copy for a request: clones the `Arc`s, not the messages.
    pub fn snapshot(&self) -> Vec<Arc<WireMessage>> {
        self.messages.clone()
    }

    /// Replace a field in a tool call's input JSON inside the history. Used by
    /// `reduce` to scrub the inline password after a login call (ADR-0068 L2).
    /// Searches from the end so only the most recent assistant message (the one
    /// still being built) is touched; the cache-pinned prefix is never altered.
    pub fn redact_tool_input(&mut self, call_id: &str, field: &str, replacement: &str) {
        for arc_msg in self.messages.iter_mut().rev() {
            let dominated = arc_msg
                .blocks
                .iter()
                .any(|b| matches!(b, ContentBlock::ToolCall { id, .. } if id == call_id));
            if !dominated {
                continue;
            }
            let msg = Arc::make_mut(arc_msg);
            for block in &mut msg.blocks {
                if let ContentBlock::ToolCall { id, input, .. } = block {
                    if id == call_id {
                        if let Some(obj) = input.as_object_mut() {
                            if obj.contains_key(field) {
                                obj.insert(field.to_owned(), Value::String(replacement.to_owned()));
                            }
                        }
                    }
                }
            }
            break;
        }
    }
}

/// A tool the model may call. Name, description and schema are compiled into
/// the program, so no device or user text can reach them.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    Refusal,
    PauseTurn,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    TextDelta(String),
    ThinkingDelta(String),
    ToolCallStart {
        id: String,
        name: String,
    },
    ToolCallInputDelta {
        id: String,
        json_fragment: String,
    },
    OpaqueBlock(Opaque),
    /// The input tokens reported for this turn reached 80% of the endpoint's
    /// context size (OpenAI-compatible endpoints only; spec Q4).
    ContextNearLimit {
        used: u64,
        limit: u64,
    },
    Stop {
        reason: StopReason,
        usage: Option<Usage>,
        /// Why the model refused, when the endpoint said (Anthropic `stop_details`).
        /// `None` unless `reason` is `Refusal`; the OpenAI-compatible path never sets it.
        refusal: Option<RefusalDetails>,
    },
}

/// Longest refusal category kept, in characters.
pub const MAX_CATEGORY_CHARS: usize = 64;
/// Longest refusal explanation kept, in characters.
pub const MAX_EXPLANATION_CHARS: usize = 300;

/// The category and explanation of a refusal. Both come from the provider, so
/// they are untrusted text: bounded here, and shown as text only (RL-04, RL-15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefusalDetails {
    /// A short code such as `cyber`; anything that is not a short code is dropped.
    pub category: Option<String>,
    /// Cut to [`MAX_EXPLANATION_CHARS`], control characters removed.
    pub explanation: Option<String>,
}

impl RefusalDetails {
    /// Reads a `stop_details` object. A missing or odd field becomes `None`.
    pub fn from_wire(details: &Value) -> Self {
        let category = details["category"]
            .as_str()
            .filter(|c| is_code(c))
            .map(str::to_owned);
        let explanation = details["explanation"]
            .as_str()
            .map(|text| {
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_EXPLANATION_CHARS)
                    .collect::<String>()
            })
            .filter(|text| !text.trim().is_empty());
        Self {
            category,
            explanation,
        }
    }
}

fn is_code(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_CATEGORY_CHARS
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Failures a turn can report. `Display` never includes a response body or a
/// request header (they may carry the key or device text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    Network,
    Timeout,
    /// 401 or 403.
    Auth,
    /// 429, with the server's `retry-after` in seconds when present.
    RateLimited {
        retry_after_s: Option<u64>,
    },
    Server(u16),
    Refusal,
    /// 400: the endpoint rejected the request parameters.
    InvalidRequest,
    /// 404: wrong address or unknown model.
    NotFound,
    ContextOverflow,
    EgressDenied,
    Protocol(&'static str),
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network => f.write_str("network error"),
            Self::Timeout => f.write_str("timed out"),
            Self::Auth => f.write_str("the endpoint rejected the credentials"),
            Self::RateLimited { .. } => f.write_str("rate limited"),
            Self::Server(code) => write!(f, "server error {code}"),
            Self::Refusal => f.write_str("the model refused the request"),
            Self::InvalidRequest => f.write_str("the endpoint rejected the request parameters"),
            Self::NotFound => f.write_str("the endpoint address or model was not found"),
            Self::ContextOverflow => f.write_str("context_overflow"),
            Self::EgressDenied => f.write_str("egress_denied"),
            Self::Protocol(what) => write!(f, "protocol error: {what}"),
        }
    }
}

impl std::error::Error for LlmError {}

/// Network policy gate, implemented by the app with `serux-network::check`.
/// `serux-llm` cannot use `serux-transport::EgressGuard` (different crate).
/// `Send + Sync`: a turn runs in an async task and the policy is shared with it.
pub trait Egress: Send + Sync {
    /// `true` when a connection to `host:port` for a model request is allowed.
    fn allows(&self, host: &str, port: u16) -> bool;
}

/// Supplies the endpoint key per request. The key is never stored in an adapter.
/// `Send + Sync` for the same reason as [`Egress`].
pub trait KeyProvider: Send + Sync {
    fn key(&self, key_ref: &str) -> Option<SecretKey>;
}

/// An endpoint key held only for the duration of one request (ADR-0043 D-P).
/// `Debug` hides the value. The buffer is overwritten on drop; this is best
/// effort without `unsafe`, and `black_box` keeps the write from being elided.
pub struct SecretKey(Vec<u8>);

impl SecretKey {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Upper;
    impl Redactor for Upper {
        fn redact(&self, raw: &str) -> Result<String, RedactError> {
            Ok(raw.to_uppercase())
        }
    }

    struct Failing;
    impl Redactor for Failing {
        fn redact(&self, _raw: &str) -> Result<String, RedactError> {
            Err(RedactError("boom".into()))
        }
    }

    #[test]
    fn redacted_text_goes_through_the_redactor() {
        let text = Redacted::through(&Upper, "abc").expect("redacts");
        assert_eq!(text.as_str(), "ABC");
    }

    #[test]
    fn redactor_failure_means_no_text_is_built() {
        assert!(Redacted::through(&Failing, "abc").is_err());
    }

    #[test]
    fn history_snapshot_shares_messages_and_later_pushes_do_not_change_it() {
        let mut history = History::new();
        history.push(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed("hi"))],
        });
        let snap = history.snapshot();
        history.push(WireMessage {
            role: Role::Assistant,
            blocks: vec![],
        });
        assert_eq!(snap.len(), 1);
        assert_eq!(history.len(), 2);
        assert!(Arc::ptr_eq(&snap[0], &history.snapshot()[0]));
    }

    #[test]
    fn error_display_has_no_body_or_header_text() {
        let text = LlmError::Server(502).to_string();
        assert_eq!(text, "server error 502");
    }
}
