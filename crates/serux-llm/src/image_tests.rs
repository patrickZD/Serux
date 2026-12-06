//! Request-body shapes of an image block (ADR-0063, DESIGN.md 4.17.5). The
//! image is a few made-up bytes; nothing here is a real screenshot.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::{
    AnthropicAdapter, AnthropicConfig, ContentBlock, Effort, ImageBlock, OpenAiAdapter,
    OpenAiConfig, Redacted, Role, TurnRequest, WireMessage,
};

const B64: &str = "iVBORw0KGgo=";

fn image() -> ContentBlock {
    ContentBlock::Image(ImageBlock {
        id: "tok".into(),
        name: "shot.png".into(),
        media_type: "image/png".into(),
        bytes: 8,
        sha256: "00".repeat(32),
        tokens: 100,
        data: Arc::from(B64),
    })
}

fn request() -> TurnRequest {
    TurnRequest {
        system: None,
        history: vec![Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed("what is this")), image()],
        })],
        tools: Vec::new(),
        max_tokens: 1000,
    }
}

#[test]
fn image_anthropic_body_has_a_base64_image_block_after_the_text() {
    let adapter = AnthropicAdapter::new(AnthropicConfig {
        base_url: "https://api.example.test".into(),
        model: "m".into(),
        key_ref: Some("cred://endpoint/main".into()),
        effort: Effort::High,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    })
    .expect("adapter");
    let body = adapter.request_body(&request());
    assert_eq!(
        body["messages"][0]["content"],
        json!([
            {"type": "text", "text": "what is this"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": B64}},
        ])
    );
}

#[test]
fn image_openai_body_has_an_image_url_part_with_a_data_url() {
    let adapter = OpenAiAdapter::new(OpenAiConfig {
        base_url: "https://api.example.test/v1".into(),
        model: "m".into(),
        key_ref: None,
        context_tokens: None,
        effort: None,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    })
    .expect("adapter");
    let body = adapter.request_body(&request());
    assert_eq!(
        body["messages"][0],
        json!({"role": "user", "content": [
            {"type": "text", "text": "what is this"},
            {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{B64}")}},
        ]})
    );
}

#[test]
fn image_openai_message_without_images_stays_a_plain_string() {
    let adapter = OpenAiAdapter::new(OpenAiConfig {
        base_url: "https://api.example.test/v1".into(),
        model: "m".into(),
        key_ref: None,
        context_tokens: None,
        effort: None,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    })
    .expect("adapter");
    let mut req = request();
    req.history = vec![Arc::new(WireMessage {
        role: Role::User,
        blocks: vec![ContentBlock::Text(Redacted::fixed("hi"))],
    })];
    let body = adapter.request_body(&req);
    assert_eq!(
        body["messages"][0],
        json!({"role": "user", "content": "hi"})
    );
}
