//! Closed-set adapter dispatch (DESIGN.md section 4.10, ADR-0043 D-J).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use crate::mock::Script;
use crate::{Egress, KeyProvider, LlmError, ScriptedAdapter, StreamEvent, WireMessage};

/// What a turn sends to the model. T49 and T50 extend it with system prompt,
/// tool definitions and sampling settings.
#[derive(Debug, Clone, Default)]
pub struct TurnRequest {
    pub history: Vec<Arc<WireMessage>>,
}

impl TurnRequest {
    pub fn empty() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterCapabilities {
    pub tool_calling: bool,
    pub context_tokens: Option<u32>,
}

/// Everything an adapter needs from the outside world.
pub struct Io<'a> {
    pub egress: &'a dyn Egress,
    pub keys: &'a dyn KeyProvider,
    /// No stream data for this long ends the turn with `Timeout`.
    pub idle_timeout: Duration,
}

/// Configured in T49. Until then `start` reports a protocol error.
#[derive(Debug, Clone, Default)]
pub struct AnthropicAdapter {}

/// Configured in T50. Until then `start` reports a protocol error.
#[derive(Debug, Clone, Default)]
pub struct OpenAiAdapter {}

// DESIGN.md §4.10: closed set, enum dispatch, no trait object.
#[derive(Debug, Clone)]
pub enum Adapter {
    Anthropic(AnthropicAdapter),
    OpenAi(OpenAiAdapter),
    Scripted(ScriptedAdapter),
}

impl Adapter {
    pub fn capabilities(&self) -> AdapterCapabilities {
        match self {
            Self::Anthropic(_) | Self::OpenAi(_) => AdapterCapabilities {
                tool_calling: true,
                context_tokens: None,
            },
            Self::Scripted(_) => AdapterCapabilities {
                tool_calling: true,
                context_tokens: None,
            },
        }
    }

    pub async fn start(&self, _req: TurnRequest, _io: &Io<'_>) -> Result<ModelStream, LlmError> {
        match self {
            Self::Scripted(s) => Ok(ModelStream::from_script(s.script.clone())),
            Self::Anthropic(_) => Err(LlmError::Protocol("anthropic adapter lands in T49")),
            Self::OpenAi(_) => Err(LlmError::Protocol("openai adapter lands in T50")),
        }
    }
}

/// A running model response. Read it with [`ModelStream::next`].
pub struct ModelStream {
    inner: Inner,
}

enum Inner {
    Events(VecDeque<Result<StreamEvent, LlmError>>),
    /// Recorded SSE bytes. The Anthropic parser (T49) turns these into events.
    RawChunks(VecDeque<Vec<u8>>),
}

impl ModelStream {
    pub(crate) fn from_script(script: Script) -> Self {
        let inner = match script {
            Script::Events(events) => Inner::Events(events),
            Script::SseChunks(chunks) => Inner::RawChunks(chunks),
        };
        Self { inner }
    }

    pub async fn next(&mut self) -> Option<Result<StreamEvent, LlmError>> {
        match &mut self.inner {
            Inner::Events(events) => events.pop_front(),
            Inner::RawChunks(chunks) if chunks.is_empty() => None,
            Inner::RawChunks(_) => Some(Err(LlmError::Protocol("sse parser lands in T49"))),
        }
    }

    /// The next recorded chunk, unparsed. Only meaningful for a scripted SSE replay.
    #[cfg(test)]
    pub(crate) async fn next_raw_chunk(&mut self) -> Option<Vec<u8>> {
        match &mut self.inner {
            Inner::RawChunks(chunks) => chunks.pop_front(),
            Inner::Events(_) => None,
        }
    }
}

#[cfg(test)]
impl Io<'static> {
    pub(crate) fn for_tests() -> Self {
        Self {
            egress: &test_support::ALLOW_ALL,
            keys: &test_support::NO_KEYS,
            idle_timeout: Duration::from_secs(5),
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub struct AllowAll;
    impl Egress for AllowAll {
        fn allows(&self, _host: &str, _port: u16) -> bool {
            true
        }
    }

    pub struct NoKeys;
    impl KeyProvider for NoKeys {
        fn key(&self, _key_ref: &str) -> Option<crate::SecretKey> {
            None
        }
    }

    pub static ALLOW_ALL: AllowAll = AllowAll;
    pub static NO_KEYS: NoKeys = NoKeys;
}
