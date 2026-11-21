//! Anthropic request assembly (DESIGN.md section 4.10.1).
//!
//! Builds the JSON body and the `anthropic-beta` header only. Sending it, with
//! the egress check, retries and timeouts, is `HttpTransport` (T49c).

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use serde_json::{json, Map, Value};

use crate::adapter::Dialect;
use crate::http::{HttpTransport, Post, TransportOptions};
use crate::profile::{Effort, Profile};
use crate::{ContentBlock, Io, LlmError, ModelStream, Role, ToolDef, TurnRequest, WireMessage};

const BETA_FALLBACKS: &str = "server-side-fallback-2026-07-01";
const BETA_COMPACTION: &str = "compact-2026-01-12";
/// API version header. One line to change if an endpoint or gateway wants
/// another; Serux sends none of the fields the newer versions reject.
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Upper bound for a recorded response.
const MAX_RECORDING_BYTES: usize = 8 * 1024 * 1024;

/// `compat` of an endpoint (DESIGN.md section 4.10.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compat {
    /// Send what the model parameter table allows.
    #[default]
    Auto,
    /// Send only the basic request, whatever the model.
    Minimal,
}

#[derive(Debug, Clone)]
pub struct AnthropicConfig {
    pub base_url: String,
    pub model: String,
    /// `cred://endpoint/<id>`; `None` when the endpoint needs no key.
    pub key_ref: Option<String>,
    pub effort: Effort,
    pub compat: Compat,
    /// Endpoint setting: allow server-side refusal fallbacks.
    pub fallbacks: bool,
    /// `http://host:port` CONNECT proxy, or `None` for a direct connection.
    pub proxy: Option<String>,
    /// `network.enabled = disabled`: only loopback targets and proxies.
    pub loopback_only: bool,
    /// Retries after the first attempt, for 429, 5xx and network errors.
    pub max_retries: u32,
    pub backoff_base: Duration,
}

/// Cheap to clone: the connection pool and settings are shared.
#[derive(Debug, Clone)]
pub struct AnthropicAdapter {
    state: Arc<State>,
}

#[derive(Debug)]
struct State {
    config: AnthropicConfig,
    url: Url,
    transport: HttpTransport,
}

impl AnthropicAdapter {
    /// Validates the endpoint settings (DESIGN.md section 4.10.3) and builds the
    /// connection pool for it.
    pub fn new(config: AnthropicConfig) -> Result<Self, LlmError> {
        let base = validate_base_url(&config.base_url)?;
        if config.loopback_only {
            let proxy_ok = match &config.proxy {
                Some(raw) => Url::parse(raw).map(|u| is_loopback(&u)).unwrap_or(false),
                None => true,
            };
            if !proxy_ok {
                return Err(LlmError::Protocol(
                    "proxy must be loopback when network is disabled",
                ));
            }
        }
        let options = TransportOptions {
            proxy: config.proxy.clone(),
            loopback_only: config.loopback_only,
            max_retries: config.max_retries,
            backoff_base: config.backoff_base,
        };
        let transport = HttpTransport::new(&base, &options)?;
        let url = Url::parse(&format!(
            "{}/v1/messages",
            base.as_str().trim_end_matches('/')
        ))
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

    /// Sends the turn and returns the live stream.
    pub(crate) async fn start(
        &self,
        req: TurnRequest,
        io: &Io<'_>,
    ) -> Result<ModelStream, LlmError> {
        let response = self.send(&req, io).await?;
        Ok(ModelStream::live(
            response,
            io.idle_timeout,
            Dialect::Anthropic,
        ))
    }

    /// Sends the turn and returns the whole response body unparsed, for
    /// recording a fixture (`examples/record_sse.rs`). Goes through the same
    /// egress check, retries and key handling as a normal turn. Capped, so a
    /// misbehaving endpoint cannot fill memory.
    pub async fn fetch_raw_sse(&self, req: TurnRequest, io: &Io<'_>) -> Result<Vec<u8>, LlmError> {
        let mut response = self.send(&req, io).await?;
        let mut raw = Vec::new();
        loop {
            match tokio::time::timeout(io.idle_timeout, response.chunk()).await {
                Ok(Ok(Some(chunk))) => raw.extend_from_slice(&chunk),
                Ok(Ok(None)) => return Ok(raw),
                Ok(Err(_)) => return Err(LlmError::Network),
                Err(_) => return Err(LlmError::Timeout),
            }
            if raw.len() > MAX_RECORDING_BYTES {
                return Err(LlmError::Protocol("recording too large"));
            }
        }
    }

    async fn send(&self, req: &TurnRequest, io: &Io<'_>) -> Result<reqwest::Response, LlmError> {
        let body = serde_json::to_vec(&self.request_body(req))
            .map_err(|_| LlmError::Protocol("request could not be encoded"))?;
        let mut headers = vec![
            ("content-type", "application/json".to_owned()),
            ("anthropic-version", ANTHROPIC_VERSION.to_owned()),
        ];
        if let Some(betas) = self.beta_header() {
            headers.push(("anthropic-beta", betas));
        }
        let post = Post {
            url: &self.state.url,
            headers: &headers,
            key_ref: self.state.config.key_ref.as_deref(),
            body: &body,
        };
        self.state.transport.post_sse(io, &post).await
    }

    fn profile(&self) -> Profile {
        match self.state.config.compat {
            Compat::Minimal => Profile::minimal(),
            Compat::Auto => Profile::for_model(&self.state.config.model),
        }
    }

    fn sends_fallbacks(&self) -> bool {
        self.profile().fallbacks && self.state.config.fallbacks
    }

    /// Value of the `anthropic-beta` header, `None` when no beta is used.
    pub(crate) fn beta_header(&self) -> Option<String> {
        let profile = self.profile();
        let mut betas = Vec::new();
        if self.sends_fallbacks() {
            betas.push(BETA_FALLBACKS);
        }
        if profile.compaction {
            betas.push(BETA_COMPACTION);
        }
        (!betas.is_empty()).then(|| betas.join(","))
    }

    /// The request body. Never carries `temperature`, `top_p` or `top_k`: the
    /// current API version rejects them and no Serux feature needs them.
    pub(crate) fn request_body(&self, req: &TurnRequest) -> Value {
        let profile = self.profile();
        let mut body = Map::new();
        body.insert("model".into(), json!(self.state.config.model));
        body.insert("max_tokens".into(), json!(req.max_tokens));
        body.insert("stream".into(), json!(true));
        if let Some(system) = &req.system {
            body.insert("system".into(), system_blocks(system.as_str()));
        }
        body.insert("messages".into(), messages_json(&req.history));
        if !req.tools.is_empty() {
            let tools: Vec<Value> = req.tools.iter().map(|t| tool_json(t, &profile)).collect();
            body.insert("tools".into(), Value::Array(tools));
            body.insert("tool_choice".into(), json!({"type": "auto"}));
        }
        self.add_model_options(&mut body, &profile);
        Value::Object(body)
    }

    fn add_model_options(&self, body: &mut Map<String, Value>, profile: &Profile) {
        if profile.adaptive_thinking {
            // `summarized` so the UI can show reasoning; newer models default to omitted.
            body.insert(
                "thinking".into(),
                json!({"type": "adaptive", "display": "summarized"}),
            );
        }
        if let Some(effort) = profile.clamp_effort(self.state.config.effort) {
            body.insert("output_config".into(), json!({"effort": effort.as_str()}));
        }
        if self.sends_fallbacks() {
            body.insert("fallbacks".into(), json!("default"));
        }
        if profile.compaction {
            body.insert(
                "context_management".into(),
                json!({"edits": [{"type": "compact_20260112"}]}),
            );
        }
    }
}

/// `https://`, or `http://` for a loopback host only; no query, fragment or
/// user info (DESIGN.md section 4.10.3).
fn validate_base_url(raw: &str) -> Result<Url, LlmError> {
    let url = Url::parse(raw).map_err(|_| LlmError::Protocol("bad base url"))?;
    let clean = url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some();
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && is_loopback(&url));
    if clean && scheme_ok {
        Ok(url)
    } else {
        Err(LlmError::Protocol(
            "base url must be https, or http on loopback",
        ))
    }
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
}

fn system_blocks(text: &str) -> Value {
    // Breakpoint after the system prompt: it and the tool list stay byte-stable.
    json!([{"type": "text", "text": text, "cache_control": {"type": "ephemeral"}}])
}

fn tool_json(tool: &ToolDef, profile: &Profile) -> Value {
    let mut out = json!({
        "name": tool.name,
        "description": tool.description,
        "input_schema": tool.input_schema,
    });
    if let Some(map) = out.as_object_mut() {
        if profile.strict_tools {
            map.insert("strict".into(), json!(true));
        }
        if profile.eager_input {
            map.insert("eager_input_streaming".into(), json!(true));
        }
    }
    out
}

fn messages_json(history: &[std::sync::Arc<WireMessage>]) -> Value {
    Value::Array(history.iter().map(|m| message_json(m)).collect())
}

fn message_json(message: &WireMessage) -> Value {
    let role = match message.role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    let blocks: Vec<Value> = message.blocks.iter().map(block_json).collect();
    json!({"role": role, "content": blocks})
}

fn block_json(block: &ContentBlock) -> Value {
    match block {
        ContentBlock::Text(text) => json!({"type": "text", "text": text.as_str()}),
        ContentBlock::ToolCall { id, name, input } => {
            json!({"type": "tool_use", "id": id, "name": name, "input": input})
        }
        ContentBlock::ToolResult {
            id,
            content,
            is_error,
        } => json!({
            "type": "tool_result",
            "tool_use_id": id,
            "content": content.as_str(),
            "is_error": is_error,
        }),
        ContentBlock::Opaque(opaque) => opaque.raw().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ContentBlock, Redacted, Role, ToolDef, WireMessage};
    use serde_json::json;
    use std::sync::Arc;

    fn config(model: &str) -> AnthropicConfig {
        AnthropicConfig {
            base_url: "https://api.anthropic.com".into(),
            model: model.into(),
            key_ref: Some("cred://endpoint/main".into()),
            effort: Effort::High,
            compat: Compat::Auto,
            fallbacks: true,
            proxy: None,
            loopback_only: false,
            max_retries: 0,
            backoff_base: Duration::from_millis(1),
        }
    }

    fn request() -> TurnRequest {
        TurnRequest {
            system: Some(Redacted::fixed("You are a serial console assistant.")),
            history: vec![Arc::new(WireMessage {
                role: Role::User,
                blocks: vec![ContentBlock::Text(Redacted::fixed("hello"))],
            })],
            tools: vec![ToolDef {
                name: "read_recent",
                description: "Read the last lines of the terminal.",
                input_schema: json!({
                    "type": "object",
                    "properties": {"lines": {"type": "integer"}},
                    "required": ["lines"],
                    "additionalProperties": false
                }),
            }],
            max_tokens: 16000,
        }
    }

    fn body(model: &str) -> serde_json::Value {
        AnthropicAdapter::new(config(model))
            .expect("new")
            .request_body(&request())
    }

    #[test]
    fn a_known_model_gets_the_full_request() {
        let b = body("claude-opus-5-5");
        assert_eq!(b["model"], "claude-opus-5-5");
        assert_eq!(b["max_tokens"], 16000);
        assert_eq!(b["stream"], true);
        assert_eq!(
            b["thinking"],
            json!({"type": "adaptive", "display": "summarized"})
        );
        assert_eq!(b["output_config"], json!({"effort": "high"}));
        assert_eq!(b["tool_choice"], json!({"type": "auto"}));
        assert_eq!(b["tools"][0]["strict"], true);
        assert_eq!(b["tools"][0]["eager_input_streaming"], true);
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(
            b["context_management"],
            json!({"edits": [{"type": "compact_20260112"}]})
        );
    }

    #[test]
    fn the_system_prompt_carries_the_cache_breakpoint() {
        let b = body("claude-opus-5-5");
        assert_eq!(
            b["system"],
            json!([{
                "type": "text",
                "text": "You are a serial console assistant.",
                "cache_control": {"type": "ephemeral"}
            }])
        );
    }

    #[test]
    fn an_unknown_model_gets_only_the_basic_request() {
        let b = body("some-future-model");
        for key in [
            "thinking",
            "output_config",
            "fallbacks",
            "context_management",
        ] {
            assert!(b.get(key).is_none(), "{key} must not be sent");
        }
        assert!(b["tools"][0].get("strict").is_none());
        assert!(b["tools"][0].get("eager_input_streaming").is_none());
        assert_eq!(b["tool_choice"], json!({"type": "auto"}));
    }

    #[test]
    fn compat_minimal_overrides_a_known_model() {
        let mut cfg = config("claude-opus-5-5");
        cfg.compat = Compat::Minimal;
        let adapter = AnthropicAdapter::new(cfg).expect("new");
        let b = adapter.request_body(&request());
        for key in [
            "thinking",
            "output_config",
            "fallbacks",
            "context_management",
        ] {
            assert!(b.get(key).is_none(), "{key} must not be sent");
        }
        assert!(b["tools"][0].get("strict").is_none());
        assert_eq!(adapter.beta_header(), None);
    }

    #[test]
    fn the_endpoint_can_turn_fallbacks_off() {
        let mut cfg = config("claude-opus-5-5");
        cfg.fallbacks = false;
        let adapter = AnthropicAdapter::new(cfg).expect("new");
        assert!(adapter.request_body(&request()).get("fallbacks").is_none());
        assert_eq!(adapter.beta_header().as_deref(), Some("compact-2026-01-12"));
    }

    #[test]
    fn beta_header_lists_exactly_the_features_the_body_uses() {
        let adapter = AnthropicAdapter::new(config("claude-opus-5-5")).expect("new");
        assert_eq!(
            adapter.beta_header().as_deref(),
            Some("server-side-fallback-2026-07-01,compact-2026-01-12")
        );
        assert_eq!(
            AnthropicAdapter::new(config("claude-haiku-4-5"))
                .expect("new")
                .beta_header(),
            None
        );
    }

    #[test]
    fn an_effort_the_model_lacks_steps_down() {
        let mut cfg = config("claude-opus-4-6");
        cfg.effort = Effort::Xhigh;
        let b = AnthropicAdapter::new(cfg)
            .expect("new")
            .request_body(&request());
        assert_eq!(b["output_config"], json!({"effort": "high"}));
    }

    #[test]
    fn without_tools_there_is_no_tool_choice() {
        let mut req = request();
        req.tools.clear();
        let b = AnthropicAdapter::new(config("claude-opus-5-5"))
            .expect("new")
            .request_body(&req);
        assert!(b.get("tools").is_none());
        assert!(b.get("tool_choice").is_none());
    }

    #[test]
    fn sampling_parameters_are_never_sent() {
        let b = body("claude-opus-5-5");
        for key in ["temperature", "top_p", "top_k"] {
            assert!(b.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn history_blocks_serialize_to_the_wire_shapes() {
        let opaque = crate::Opaque::from_response(
            json!({"type": "thinking", "thinking": "t", "signature": "S"}),
        );
        let mut req = request();
        req.history = vec![
            Arc::new(WireMessage {
                role: Role::Assistant,
                blocks: vec![
                    ContentBlock::Opaque(opaque),
                    ContentBlock::ToolCall {
                        id: "toolu_A".into(),
                        name: "read_recent".into(),
                        input: json!({"lines": 20}),
                    },
                ],
            }),
            Arc::new(WireMessage {
                role: Role::User,
                blocks: vec![ContentBlock::ToolResult {
                    id: "toolu_A".into(),
                    content: Redacted::fixed("line 1"),
                    is_error: false,
                }],
            }),
        ];
        let b = AnthropicAdapter::new(config("claude-opus-5-5"))
            .expect("new")
            .request_body(&req);
        assert_eq!(
            b["messages"],
            json!([
                {"role": "assistant", "content": [
                    {"type": "thinking", "thinking": "t", "signature": "S"},
                    {"type": "tool_use", "id": "toolu_A", "name": "read_recent", "input": {"lines": 20}}
                ]},
                {"role": "user", "content": [
                    {"type": "tool_result", "tool_use_id": "toolu_A", "content": "line 1", "is_error": false}
                ]}
            ])
        );
    }
}
