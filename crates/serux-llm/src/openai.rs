//! OpenAI-compatible adapter (DESIGN.md section 4.10.2): `POST {base_url}`.
//!
//! The person writes the full endpoint URL including the path (e.g.
//! `https://api.openai.com/v1/chat/completions`). The adapter does not append
//! any path component.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde_json::{json, Map, Value};

use crate::adapter::Dialect;
use crate::http::{open_endpoint, EndpointSettings, HttpTransport, KeyHeader, Post};
use crate::profile::Effort;
use crate::{
    AdapterCapabilities, ContentBlock, Io, LlmError, ModelStream, Redacted, Role, StreamEvent,
    ToolDef, TurnRequest, WireMessage,
};

/// A tool no real turn uses, for [`OpenAiAdapter::probe_tools`].
const PROBE_TOOL: &str = "serux_ping";

#[derive(Debug, Clone)]
pub struct OpenAiConfig {
    /// Ends with the API prefix the server expects, usually `/v1`.
    pub base_url: String,
    pub model: String,
    /// `cred://endpoint/<id>`; `None` for servers that need no key (local Ollama).
    pub key_ref: Option<String>,
    /// From the endpoint settings; decides when `ContextNearLimit` fires.
    pub context_tokens: Option<u64>,
    /// Thinking effort. Sent as `reasoning_effort` (low/medium/high) in the
    /// request body (DESIGN.md 4.10.2). `None` means the parameter is omitted.
    pub effort: Option<Effort>,
    pub proxy: Option<String>,
    pub loopback_only: bool,
    pub max_retries: u32,
    pub backoff_base: Duration,
}

/// Result of the tool-call probe (F-LLM-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSupport {
    Yes,
    /// The endpoint answered without calling the tool, or rejected the request.
    /// Such an endpoint is analysis-only (`observe` mode).
    No,
}

/// Cheap to clone: the connection pool and settings are shared.
#[derive(Debug, Clone)]
pub struct OpenAiAdapter {
    state: Arc<State>,
}

#[derive(Debug)]
struct State {
    config: OpenAiConfig,
    url: Url,
    transport: HttpTransport,
}

impl OpenAiAdapter {
    pub fn new(config: OpenAiConfig) -> Result<Self, LlmError> {
        let (base, transport) = open_endpoint(&EndpointSettings {
            base_url: &config.base_url,
            proxy: config.proxy.as_deref(),
            loopback_only: config.loopback_only,
            max_retries: config.max_retries,
            backoff_base: config.backoff_base,
        })?;
        let url = Url::parse(base.as_str().trim_end_matches('/'))
            .map_err(|_| LlmError::Protocol("bad base url"))?;
        let state = State {
            config,
            url,
            transport,
        };
        Ok(Self {
            state: Arc::new(state),
        })
    }

    pub fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            tool_calling: true,
            context_tokens: self.state.config.context_tokens.map(|t| t as u32),
        }
    }

    pub(crate) async fn start(
        &self,
        req: TurnRequest,
        io: &Io<'_>,
    ) -> Result<ModelStream, LlmError> {
        let body = serde_json::to_vec(&self.request_body(&req))
            .map_err(|_| LlmError::Protocol("request could not be encoded"))?;
        let headers = [("content-type", "application/json".to_owned())];
        let post = Post {
            url: &self.state.url,
            headers: &headers,
            key_ref: self.state.config.key_ref.as_deref(),
            key_header: KeyHeader::Bearer,
            body: &body,
        };
        let response = self.state.transport.post_sse(io, &post).await?;
        let dialect = Dialect::OpenAi {
            context_tokens: self.state.config.context_tokens,
        };
        Ok(ModelStream::live(response, io.idle_timeout, dialect))
    }

    /// Asks the model to call a harmless tool (F-LLM-03). `Yes` if it did, `No`
    /// if it answered in text or the endpoint rejected the request with a 400.
    /// Any other failure (network, key, policy) is an error, not a `No`: a
    /// passing outage must not mark an endpoint analysis-only.
    pub async fn probe_tools(&self, io: &Io<'_>) -> Result<ToolSupport, LlmError> {
        let req = TurnRequest {
            system: None,
            history: vec![Arc::new(WireMessage {
                role: Role::User,
                blocks: vec![ContentBlock::Text(Redacted::fixed(
                    "Call the serux_ping tool now. Do not answer in text.",
                ))],
            })],
            tools: vec![ToolDef {
                name: PROBE_TOOL,
                description: "Connectivity check. Takes no input and has no effect.",
                input_schema: json!({"type": "object", "properties": {}}),
            }],
            max_tokens: 256,
        };
        let mut stream = match self.start(req, io).await {
            Ok(stream) => stream,
            Err(LlmError::InvalidRequest) => return Ok(ToolSupport::No),
            Err(other) => return Err(other),
        };
        while let Some(item) = stream.next().await {
            match item {
                Ok(StreamEvent::ToolCallStart { name, .. }) if name == PROBE_TOOL => {
                    return Ok(ToolSupport::Yes)
                }
                Ok(_) => {}
                Err(LlmError::InvalidRequest) => return Ok(ToolSupport::No),
                Err(other) => return Err(other),
            }
        }
        Ok(ToolSupport::No)
    }

    /// The request body as it goes on the wire, for other crates' tests (AC-119).
    #[cfg(feature = "testing")]
    pub fn wire_body(&self, req: &TurnRequest) -> Value {
        self.request_body(req)
    }

    pub(crate) fn request_body(&self, req: &TurnRequest) -> Value {
        let mut body = Map::new();
        body.insert("model".into(), json!(self.state.config.model));
        body.insert("stream".into(), json!(true));
        body.insert("stream_options".into(), json!({"include_usage": true}));
        body.insert("max_tokens".into(), json!(req.max_tokens));
        body.insert("messages".into(), Value::Array(messages_json(req)));
        if !req.tools.is_empty() {
            let tools: Vec<Value> = req.tools.iter().map(tool_json).collect();
            body.insert("tools".into(), Value::Array(tools));
            body.insert("tool_choice".into(), json!("auto"));
        }
        // DESIGN.md §4.10.2: reasoning_effort for models that support it.
        if let Some(effort) = self.state.config.effort {
            body.insert("reasoning_effort".into(), json!(openai_effort(effort)));
        }
        Value::Object(body)
    }
}

/// Maps `Effort` to the OpenAI `reasoning_effort` string. OpenAI accepts
/// `low`, `medium` and `high`; Anthropic-only levels above `high` are clamped
/// to `high` (DESIGN.md 4.10.2).
fn openai_effort(effort: Effort) -> &'static str {
    match effort {
        Effort::Low => "low",
        Effort::Medium => "medium",
        // xhigh and max have no OpenAI equivalent; high is the ceiling.
        Effort::High | Effort::Xhigh | Effort::Max => "high",
    }
}

fn tool_json(tool: &ToolDef) -> Value {
    json!({"type": "function", "function": {
        "name": tool.name,
        "description": tool.description,
        "parameters": tool.input_schema,
    }})
}

fn messages_json(req: &TurnRequest) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(system) = &req.system {
        out.push(json!({"role": "system", "content": system.as_str()}));
    }
    for message in &req.history {
        match message.role {
            Role::User => push_user(message, &mut out),
            Role::Assistant => push_assistant(message, &mut out),
        }
    }
    out
}

/// Tool results first, each its own `tool` message, then any plain text.
fn push_user(message: &WireMessage, out: &mut Vec<Value>) {
    let mut texts = Vec::new();
    let mut images = Vec::new();
    for block in &message.blocks {
        match block {
            ContentBlock::ToolResult {
                id,
                content,
                is_error,
            } => {
                // The format has no error flag, so the text carries it.
                let text = if *is_error {
                    format!("[tool error] {}", content.as_str())
                } else {
                    content.as_str().to_owned()
                };
                out.push(json!({"role": "tool", "tool_call_id": id, "content": text}));
            }
            ContentBlock::Text(text) => texts.push(text.as_str()),
            ContentBlock::Image(image) => images.push(image),
            ContentBlock::ToolCall { .. } | ContentBlock::Opaque(_) => {}
        }
    }
    if images.is_empty() {
        if !texts.is_empty() {
            out.push(json!({"role": "user", "content": texts.join("\n\n")}));
        }
        return;
    }
    // Content parts: the text first, then each image as a `data:` URL.
    let mut parts = Vec::new();
    if !texts.is_empty() {
        parts.push(json!({"type": "text", "text": texts.join("\n\n")}));
    }
    for image in images {
        let url = format!("data:{};base64,{}", image.media_type, image.data);
        parts.push(json!({"type": "image_url", "image_url": {"url": url}}));
    }
    out.push(json!({"role": "user", "content": parts}));
}

fn push_assistant(message: &WireMessage, out: &mut Vec<Value>) {
    let mut texts = Vec::new();
    let mut calls = Vec::new();
    for block in &message.blocks {
        match block {
            ContentBlock::Text(text) => texts.push(text.as_str()),
            ContentBlock::ToolCall { id, name, input } => calls.push(json!({
                "id": id,
                "type": "function",
                "function": {"name": name, "arguments": input.to_string()},
            })),
            // Provider blocks (signed thinking and the like) are meaningless here.
            ContentBlock::Opaque(_) | ContentBlock::ToolResult { .. } | ContentBlock::Image(_) => {}
        }
    }
    if texts.is_empty() && calls.is_empty() {
        return;
    }
    let content = if texts.is_empty() {
        Value::Null
    } else {
        json!(texts.join("\n\n"))
    };
    let mut entry = json!({"role": "assistant", "content": content});
    if !calls.is_empty() {
        entry["tool_calls"] = Value::Array(calls);
    }
    out.push(entry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContentBlock, Redacted, Role, ToolDef, WireMessage};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::Duration;

    fn config() -> OpenAiConfig {
        OpenAiConfig {
            base_url: "https://llm.example.com/v1/chat/completions".into(),
            model: "qwen3".into(),
            key_ref: Some("cred://endpoint/local".into()),
            context_tokens: Some(32768),
            effort: None,
            proxy: None,
            loopback_only: false,
            max_retries: 0,
            backoff_base: Duration::from_millis(1),
        }
    }

    fn tool() -> ToolDef {
        ToolDef {
            name: "read_recent",
            description: "Read the last lines of the terminal.",
            input_schema: json!({"type": "object", "properties": {"lines": {"type": "integer"}}}),
        }
    }

    fn user(text: &'static str) -> Arc<WireMessage> {
        Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed(text))],
        })
    }

    fn request() -> TurnRequest {
        TurnRequest {
            system: Some(Redacted::fixed("You are a console assistant.")),
            history: vec![user("hello")],
            tools: vec![tool()],
            max_tokens: 4000,
        }
    }

    fn body(req: &TurnRequest) -> serde_json::Value {
        OpenAiAdapter::new(config()).expect("new").request_body(req)
    }

    #[test]
    fn the_request_streams_with_usage_and_offers_tools_automatically() {
        let b = body(&request());
        assert_eq!(b["model"], "qwen3");
        assert_eq!(b["stream"], true);
        assert_eq!(b["stream_options"], json!({"include_usage": true}));
        assert_eq!(b["max_tokens"], 4000);
        assert_eq!(b["tool_choice"], "auto");
        assert_eq!(
            b["tools"][0],
            json!({"type": "function", "function": {
                "name": "read_recent",
                "description": "Read the last lines of the terminal.",
                "parameters": {"type": "object", "properties": {"lines": {"type": "integer"}}}
            }})
        );
    }

    #[test]
    fn without_tools_the_request_has_no_tools_and_no_tool_choice() {
        let mut req = request();
        req.tools.clear();
        let b = body(&req);
        assert!(b.get("tools").is_none() && b.get("tool_choice").is_none());
    }

    #[test]
    fn the_system_prompt_is_the_first_message() {
        let b = body(&request());
        assert_eq!(
            b["messages"][0],
            json!({"role": "system", "content": "You are a console assistant."})
        );
        assert_eq!(
            b["messages"][1],
            json!({"role": "user", "content": "hello"})
        );
    }

    #[test]
    fn a_tool_round_becomes_assistant_tool_calls_then_tool_messages() {
        let mut req = request();
        req.history = vec![
            user("look"),
            Arc::new(WireMessage {
                role: Role::Assistant,
                blocks: vec![
                    ContentBlock::Text(Redacted::fixed("Reading.")),
                    ContentBlock::ToolCall {
                        id: "call_1".into(),
                        name: "read_recent".into(),
                        input: json!({"lines": 20}),
                    },
                ],
            }),
            Arc::new(WireMessage {
                role: Role::User,
                blocks: vec![ContentBlock::ToolResult {
                    id: "call_1".into(),
                    content: Redacted::fixed("line one"),
                    is_error: false,
                }],
            }),
        ];
        let b = body(&req);
        assert_eq!(
            b["messages"][2],
            json!({"role": "assistant", "content": "Reading.", "tool_calls": [{
                "id": "call_1", "type": "function",
                "function": {"name": "read_recent", "arguments": "{\"lines\":20}"}
            }]})
        );
        assert_eq!(
            b["messages"][3],
            json!({"role": "tool", "tool_call_id": "call_1", "content": "line one"})
        );
    }

    #[test]
    fn an_assistant_turn_with_only_a_tool_call_has_null_content() {
        let mut req = request();
        req.history = vec![Arc::new(WireMessage {
            role: Role::Assistant,
            blocks: vec![ContentBlock::ToolCall {
                id: "call_9".into(),
                name: "read_recent".into(),
                input: json!({}),
            }],
        })];
        assert_eq!(
            body(&req)["messages"][1]["content"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn an_error_result_is_marked_in_its_text_since_the_format_has_no_flag() {
        let mut req = request();
        req.history = vec![Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::ToolResult {
                id: "call_1".into(),
                content: Redacted::fixed("no such range"),
                is_error: true,
            }],
        })];
        assert_eq!(
            body(&req)["messages"][1]["content"],
            "[tool error] no such range"
        );
    }

    #[test]
    fn opaque_provider_blocks_are_never_sent_to_this_protocol() {
        let mut req = request();
        let opaque = crate::Opaque::from_response(json!({"type": "thinking", "signature": "S"}));
        req.history = vec![Arc::new(WireMessage {
            role: Role::Assistant,
            blocks: vec![
                ContentBlock::Opaque(opaque),
                ContentBlock::Text(Redacted::fixed("ok")),
            ],
        })];
        let b = body(&req);
        assert_eq!(b["messages"][1]["content"], "ok");
        assert!(!b.to_string().contains("signature"));
    }

    #[test]
    fn sampling_parameters_are_never_sent() {
        let b = body(&request());
        for key in ["temperature", "top_p", "top_k"] {
            assert!(b.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn reasoning_effort_is_sent_when_configured() {
        let mut cfg = config();
        cfg.effort = Some(Effort::Medium);
        let adapter = OpenAiAdapter::new(cfg).expect("new");
        let req = request();
        let b = adapter.request_body(&req);
        assert_eq!(b["reasoning_effort"], "medium");
    }

    #[test]
    fn reasoning_effort_is_absent_when_not_configured() {
        let b = body(&request());
        assert!(b.get("reasoning_effort").is_none());
    }

    #[test]
    fn xhigh_and_max_clamp_to_high_for_openai() {
        for level in [Effort::Xhigh, Effort::Max] {
            let mut cfg = config();
            cfg.effort = Some(level);
            let adapter = OpenAiAdapter::new(cfg).expect("new");
            let b = adapter.request_body(&request());
            assert_eq!(b["reasoning_effort"], "high", "{level:?}");
        }
    }

    #[test]
    fn the_adapter_reports_its_context_size_and_tool_support() {
        let caps = OpenAiAdapter::new(config()).expect("new").capabilities();
        assert_eq!(caps.context_tokens, Some(32768));
        assert!(caps.tool_calling);
    }
}
