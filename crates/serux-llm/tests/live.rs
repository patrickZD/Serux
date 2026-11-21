//! Tests against a real model endpoint. All are `#[ignore]`: CI never runs them
//! (CLAUDE.md, testing strategy). Run by hand:
//!
//! ```text
//! SERUX_LIVE_KEY=sk-... cargo test -p serux-llm --test live -- --ignored
//! ```
//!
//! The key comes from the environment only. Optional: `SERUX_LIVE_BASE_URL`,
//! `SERUX_LIVE_MODEL`. These tests print no request or response content.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use serux_llm::{
    Adapter, AnthropicAdapter, AnthropicConfig, Compat, ContentBlock, Effort, Egress, Io,
    KeyProvider, Redacted, Role, SecretKey, StopReason, StreamEvent, ToolDef, TurnRequest,
    WireMessage,
};

struct AllowAll;
impl Egress for AllowAll {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        true
    }
}

struct EnvKey;
impl KeyProvider for EnvKey {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        std::env::var("SERUX_LIVE_KEY")
            .ok()
            .map(|k| SecretKey::new(k.into_bytes()))
    }
}

fn adapter() -> Adapter {
    assert!(
        std::env::var("SERUX_LIVE_KEY").is_ok(),
        "set SERUX_LIVE_KEY to run the live tests"
    );
    let config = AnthropicConfig {
        base_url: std::env::var("SERUX_LIVE_BASE_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".into()),
        model: std::env::var("SERUX_LIVE_MODEL").unwrap_or_else(|_| "claude-opus-5-5".into()),
        key_ref: Some("cred://endpoint/live".into()),
        effort: Effort::Low,
        compat: Compat::Auto,
        fallbacks: true,
        proxy: None,
        loopback_only: false,
        max_retries: 1,
        backoff_base: Duration::from_secs(1),
    };
    Adapter::Anthropic(AnthropicAdapter::new(config).expect("adapter"))
}

fn request(prompt: &'static str, tools: Vec<ToolDef>) -> TurnRequest {
    TurnRequest {
        system: Some(Redacted::fixed("You are a terse test assistant.")),
        history: vec![Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed(prompt))],
        })],
        tools,
        max_tokens: 2000,
    }
}

fn run_turn(req: TurnRequest) -> Vec<StreamEvent> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    rt.block_on(async {
        let (egress, keys) = (AllowAll, EnvKey);
        let io = Io {
            egress: &egress,
            keys: &keys,
            idle_timeout: Duration::from_secs(120),
        };
        let mut stream = adapter().start(req, &io).await.expect("start");
        let mut events = Vec::new();
        while let Some(item) = stream.next().await {
            events.push(item.expect("stream event"));
        }
        events
    })
}

#[test]
#[ignore = "calls a real endpoint; needs SERUX_LIVE_KEY"]
fn a_plain_turn_streams_text_and_ends_normally() {
    let events = run_turn(request("Reply with the single word: pong.", Vec::new()));
    assert!(events
        .iter()
        .any(|e| matches!(e, StreamEvent::TextDelta(_))));
    assert!(matches!(
        events.last(),
        Some(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            ..
        })
    ));
}

#[test]
#[ignore = "calls a real endpoint; needs SERUX_LIVE_KEY"]
fn a_tool_turn_asks_for_the_tool_with_valid_json() {
    let tool = ToolDef {
        name: "read_recent",
        description: "Read the last lines of the terminal.",
        input_schema: json!({
            "type": "object",
            "properties": {"lines": {"type": "integer"}},
            "required": ["lines"],
            "additionalProperties": false
        }),
    };
    let events = run_turn(request(
        "Call the read_recent tool with lines set to 5, then stop.",
        vec![tool],
    ));
    assert!(events
        .iter()
        .any(|e| matches!(e, StreamEvent::ToolCallStart { name, .. } if name == "read_recent")));
    let input: String = events
        .iter()
        .filter_map(|e| match e {
            StreamEvent::ToolCallInputDelta { json_fragment, .. } => Some(json_fragment.as_str()),
            _ => None,
        })
        .collect();
    let parsed: serde_json::Value = serde_json::from_str(&input).expect("tool input is json");
    assert_eq!(parsed["lines"], 5);
    assert!(matches!(
        events.last(),
        Some(StreamEvent::Stop {
            reason: StopReason::ToolUse,
            ..
        })
    ));
}
