//! What each protocol puts on the wire for the tools (DESIGN.md 4.9.14, AC-119,
//! RL-28). The request body is built by the real adapters; only the model is
//! not asked. Test names start with `web_wire_`.

use std::time::Duration;

use serde_json::Value;
use serux_llm::{
    AnthropicAdapter, AnthropicConfig, Effort, OpenAiAdapter, OpenAiConfig, ToolDef, TurnRequest,
};

use crate::tools::tool_defs;
use crate::web::schema::web_tool_defs;

const BANNED: [&str; 5] = [
    "web_search_",
    "web_fetch_",
    "deepseek_",
    "\"type\":\"web",
    "web_search\",\"type",
];

fn anthropic() -> AnthropicAdapter {
    AnthropicAdapter::new(AnthropicConfig {
        base_url: "https://api.example.invalid".into(),
        model: "claude-opus-5-5".into(),
        key_ref: None,
        effort: Effort::High,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    })
    .expect("adapter")
}

fn openai() -> OpenAiAdapter {
    OpenAiAdapter::new(OpenAiConfig {
        base_url: "https://api.example.invalid/v1".into(),
        model: "qwen3".into(),
        key_ref: None,
        context_tokens: None,
        effort: None,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    })
    .expect("adapter")
}

fn request(tools: Vec<ToolDef>) -> TurnRequest {
    let mut req = TurnRequest::empty();
    req.tools = tools;
    req
}

fn with_web() -> Vec<ToolDef> {
    let mut all = tool_defs();
    all.extend(web_tool_defs());
    all
}

/// The tool entries of a body, whatever the protocol calls its name field.
fn names(body: &Value) -> Vec<String> {
    let Some(tools) = body.get("tools").and_then(Value::as_array) else {
        return Vec::new();
    };
    tools
        .iter()
        .map(|t| {
            t["name"]
                .as_str()
                .or_else(|| t["function"]["name"].as_str())
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

/// The tools of every request, as `tool_defs()` lists them.
fn read() -> Vec<&'static str> {
    tool_defs().iter().map(|d| d.name).collect()
}

#[test]
fn web_wire_without_the_web_tools_neither_protocol_mentions_them() {
    for body in [
        anthropic().wire_body(&request(tool_defs())),
        openai().wire_body(&request(tool_defs())),
    ] {
        assert_eq!(names(&body), read());
        let text = body.to_string();
        assert!(
            !text.contains("web_search") && !text.contains("web_fetch"),
            "{text}"
        );
    }
}

#[test]
fn web_wire_with_the_web_tools_only_the_two_client_functions_are_added() {
    for body in [
        anthropic().wire_body(&request(with_web())),
        openai().wire_body(&request(with_web())),
    ] {
        let mut expected: Vec<&str> = read();
        expected.extend(["web_search", "web_fetch"]);
        assert_eq!(names(&body), expected, "read tools first");
        let text = body.to_string();
        for banned in BANNED {
            assert!(!text.contains(banned), "{banned} in {text}");
        }
    }
}

#[test]
fn web_wire_the_anthropic_definitions_are_strict_client_tools_and_have_no_type() {
    let body = anthropic().wire_body(&request(with_web()));
    for tool in body["tools"].as_array().unwrap() {
        if tool["name"] == "web_search" || tool["name"] == "web_fetch" {
            assert_eq!(tool["strict"], true, "{tool}");
            assert!(
                tool.get("type").is_none(),
                "a typed tool would be a hosted one: {tool}"
            );
            assert_eq!(tool["input_schema"]["additionalProperties"], false);
        }
    }
}

#[test]
fn web_wire_the_openai_definitions_are_plain_functions_without_strict() {
    let body = openai().wire_body(&request(with_web()));
    for tool in body["tools"].as_array().unwrap() {
        assert_eq!(tool["type"], "function", "{tool}");
        assert!(!tool.to_string().contains("\"strict\""), "{tool}");
    }
}

#[test]
fn web_wire_an_analysis_only_endpoint_sends_no_tools_at_all() {
    for body in [
        anthropic().wire_body(&request(Vec::new())),
        openai().wire_body(&request(Vec::new())),
    ] {
        assert!(names(&body).is_empty());
        let text = body.to_string();
        assert!(
            !text.contains("web_search") && !text.contains("web_fetch"),
            "{text}"
        );
    }
}

#[test]
fn web_wire_the_two_protocols_carry_the_same_input_schema() {
    let a = anthropic().wire_body(&request(web_tool_defs()));
    let o = openai().wire_body(&request(web_tool_defs()));
    for (i, name) in ["web_search", "web_fetch"].iter().enumerate() {
        assert_eq!(a["tools"][i]["name"], *name);
        assert_eq!(
            a["tools"][i]["input_schema"],
            o["tools"][i]["function"]["parameters"]
        );
    }
}
