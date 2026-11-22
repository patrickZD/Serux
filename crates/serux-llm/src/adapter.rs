//! Closed-set adapter dispatch (DESIGN.md section 4.10, ADR-0043 D-J).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use crate::anthropic_stream::StreamMapper;
use crate::mock::Script;
use crate::openai_stream::OpenAiMapper;
use crate::sse::{SseEvent, SseParser};
use crate::{AnthropicAdapter, OpenAiAdapter};
use crate::{
    Egress, KeyProvider, LlmError, Redacted, ScriptedAdapter, StreamEvent, ToolDef, WireMessage,
};

/// What a turn sends to the model. Built by `serux-agent`; no field holds a raw
/// string, so unredacted text cannot reach an adapter (ADR-0043 D-E).
#[derive(Debug, Clone)]
pub struct TurnRequest {
    pub system: Option<Redacted>,
    pub history: Vec<Arc<WireMessage>>,
    pub tools: Vec<ToolDef>,
    pub max_tokens: u32,
}

impl TurnRequest {
    pub fn empty() -> Self {
        Self {
            system: None,
            history: Vec::new(),
            tools: Vec::new(),
            max_tokens: 4096,
        }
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
            Self::Anthropic(_) => AdapterCapabilities {
                tool_calling: true,
                context_tokens: None,
            },
            Self::OpenAi(a) => a.capabilities(),
            Self::Scripted(_) => AdapterCapabilities {
                tool_calling: true,
                context_tokens: None,
            },
        }
    }

    pub async fn start(&self, req: TurnRequest, io: &Io<'_>) -> Result<ModelStream, LlmError> {
        match self {
            Self::Scripted(s) => s.start(req),
            Self::Anthropic(a) => a.start(req, io).await,
            Self::OpenAi(a) => a.start(req, io).await,
        }
    }
}

/// A running model response. Read it with [`ModelStream::next`].
pub struct ModelStream {
    inner: Inner,
}

enum Inner {
    Events(VecDeque<Result<StreamEvent, LlmError>>),
    /// Events, then silence forever (a server that never closes the stream).
    Hang(VecDeque<Result<StreamEvent, LlmError>>),
    /// Recorded SSE bytes, run through the same parser and mapper a live
    /// response uses.
    Replay(Box<Replay>),
    Live(Box<Live>),
}

/// Which streaming format a response is in.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Dialect {
    Anthropic,
    OpenAi { context_tokens: Option<u64> },
}

/// The event mapper of one streaming format.
enum Mapper {
    Anthropic(StreamMapper),
    OpenAi(OpenAiMapper),
}

impl Mapper {
    fn map(&mut self, event: &SseEvent) -> Result<Vec<StreamEvent>, LlmError> {
        match self {
            Self::Anthropic(m) => m.map(event),
            Self::OpenAi(m) => m.map(event),
        }
    }

    /// Events still owed when the byte stream ends, or the error that ending was.
    fn finish(&mut self, parser_has_pending: bool) -> Result<Vec<StreamEvent>, LlmError> {
        match self {
            Self::Anthropic(m) => m.finish(parser_has_pending).map(|()| Vec::new()),
            Self::OpenAi(m) => m.finish(parser_has_pending),
        }
    }
}

/// SSE bytes in, `StreamEvent`s out. Any error ends the stream.
struct Pipe {
    parser: SseParser,
    mapper: Mapper,
    ready: VecDeque<Result<StreamEvent, LlmError>>,
    ended: bool,
}

impl Pipe {
    fn new(dialect: Dialect) -> Self {
        let mapper = match dialect {
            Dialect::Anthropic => Mapper::Anthropic(StreamMapper::default()),
            Dialect::OpenAi { context_tokens } => Mapper::OpenAi(OpenAiMapper::new(context_tokens)),
        };
        Self {
            parser: SseParser::default(),
            mapper,
            ready: VecDeque::new(),
            ended: false,
        }
    }

    fn feed(&mut self, chunk: &[u8]) {
        let events = match self.parser.push(chunk) {
            Ok(events) => events,
            Err(e) => return self.fail(e),
        };
        for event in events {
            match self.mapper.map(&event) {
                Ok(mapped) => self.ready.extend(mapped.into_iter().map(Ok)),
                Err(e) => return self.fail(e),
            }
        }
    }

    /// The byte stream ended. Ending before `message_stop` is a cut connection.
    fn finish(&mut self) {
        self.ended = true;
        match self.mapper.finish(self.parser.has_pending()) {
            Ok(tail) => self.ready.extend(tail.into_iter().map(Ok)),
            Err(e) => self.ready.push_back(Err(e)),
        }
    }

    fn fail(&mut self, error: LlmError) {
        self.ended = true;
        self.ready.push_back(Err(error));
    }
}

struct Replay {
    chunks: VecDeque<Vec<u8>>,
    pipe: Pipe,
}

struct Live {
    response: reqwest::Response,
    idle_timeout: Duration,
    pipe: Pipe,
}

impl Live {
    async fn advance(&mut self) {
        match tokio::time::timeout(self.idle_timeout, self.response.chunk()).await {
            Ok(Ok(Some(chunk))) => self.pipe.feed(&chunk),
            Ok(Ok(None)) => self.pipe.finish(),
            Ok(Err(_)) => self.pipe.fail(LlmError::Network),
            Err(_) => self.pipe.fail(LlmError::Timeout),
        }
    }
}

impl ModelStream {
    pub(crate) fn from_script(script: Script) -> Self {
        let inner = match script {
            Script::Events(events) => Inner::Events(events),
            Script::Hang(events) => Inner::Hang(events),
            Script::SseChunks(chunks, dialect) => Inner::Replay(Box::new(Replay {
                chunks,
                pipe: Pipe::new(dialect),
            })),
        };
        Self { inner }
    }

    pub(crate) fn live(
        response: reqwest::Response,
        idle_timeout: Duration,
        dialect: Dialect,
    ) -> Self {
        let live = Live {
            response,
            idle_timeout,
            pipe: Pipe::new(dialect),
        };
        Self {
            inner: Inner::Live(Box::new(live)),
        }
    }

    pub async fn next(&mut self) -> Option<Result<StreamEvent, LlmError>> {
        loop {
            let pipe = match &mut self.inner {
                Inner::Events(events) => return events.pop_front(),
                Inner::Hang(events) => match events.pop_front() {
                    Some(item) => return Some(item),
                    None => std::future::pending().await,
                },
                Inner::Replay(r) => &mut r.pipe,
                Inner::Live(l) => &mut l.pipe,
            };
            if let Some(item) = pipe.ready.pop_front() {
                return Some(item);
            }
            if pipe.ended {
                return None;
            }
            match &mut self.inner {
                Inner::Replay(r) => match r.chunks.pop_front() {
                    Some(chunk) => r.pipe.feed(&chunk),
                    None => r.pipe.finish(),
                },
                Inner::Live(l) => l.advance().await,
                Inner::Events(_) | Inner::Hang(_) => {}
            }
        }
    }

    /// The next recorded chunk, unparsed. Only meaningful for a scripted SSE replay.
    #[cfg(test)]
    pub(crate) async fn next_raw_chunk(&mut self) -> Option<Vec<u8>> {
        match &mut self.inner {
            Inner::Replay(replay) => replay.chunks.pop_front(),
            _ => None,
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
