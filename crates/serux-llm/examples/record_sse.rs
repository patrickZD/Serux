//! Records one real streamed response as a sanitised SSE fixture (todo T49d).
//!
//! ```text
//! SERUX_LIVE_KEY=sk-... cargo run -p serux-llm --example record_sse -- text out.txt
//! SERUX_LIVE_KEY=sk-... cargo run -p serux-llm --example record_sse -- tool out.txt
//! ```
//!
//! Optional: `SERUX_LIVE_BASE_URL` (default `https://api.anthropic.com`) and
//! `SERUX_LIVE_MODEL` (default `claude-opus-5-5`). The key is read from the
//! environment only and is never printed or written. Run it by hand; CI never
//! calls a real endpoint.

use std::time::Duration;

use serde_json::json;
use serux_llm::{
    sanitize_recording, AnthropicAdapter, AnthropicConfig, Compat, ContentBlock, Effort, Egress,
    Io, KeyProvider, Redacted, Role, SecretKey, ToolDef, TurnRequest, WireMessage,
};

struct AllowHost(String);

impl Egress for AllowHost {
    fn allows(&self, host: &str, _port: u16) -> bool {
        host == self.0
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

fn scenario(name: &str) -> Option<TurnRequest> {
    let (prompt, tools) = match name {
        "text" => ("Reply with the single word: pong.", Vec::new()),
        "tool" => (
            "Call the read_recent tool with lines set to 5, then stop.",
            vec![ToolDef {
                name: "read_recent",
                description: "Read the last lines of the terminal.",
                input_schema: json!({
                    "type": "object",
                    "properties": {"lines": {"type": "integer"}},
                    "required": ["lines"],
                    "additionalProperties": false
                }),
            }],
        ),
        _ => return None,
    };
    Some(TurnRequest {
        system: Some(Redacted::fixed("You are a terse test assistant.")),
        history: vec![std::sync::Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed(prompt))],
        })],
        tools,
        max_tokens: 2000,
    })
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [name, out] = args.as_slice() else {
        return Err("usage: record_sse <text|tool> <output file>".into());
    };
    let request = scenario(name).ok_or("scenario must be `text` or `tool`")?;
    if std::env::var("SERUX_LIVE_KEY").is_err() {
        return Err("set SERUX_LIVE_KEY".into());
    }
    let base_url =
        std::env::var("SERUX_LIVE_BASE_URL").unwrap_or_else(|_| "https://api.anthropic.com".into());
    let host = host_of(&base_url)?;
    let model = std::env::var("SERUX_LIVE_MODEL").unwrap_or_else(|_| "claude-opus-5-5".into());
    let adapter = AnthropicAdapter::new(AnthropicConfig {
        base_url,
        model,
        key_ref: Some("cred://endpoint/live".into()),
        effort: Effort::Low,
        compat: Compat::Auto,
        fallbacks: true,
        proxy: None,
        loopback_only: false,
        max_retries: 1,
        backoff_base: Duration::from_secs(1),
    })
    .map_err(|e| e.to_string())?;
    let egress = AllowHost(host);
    let io = Io {
        egress: &egress,
        keys: &EnvKey,
        idle_timeout: Duration::from_secs(120),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let raw = runtime
        .block_on(adapter.fetch_raw_sse(request, &io))
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8(raw).map_err(|_| "response is not utf-8".to_string())?;
    let clean = sanitize_recording(&text);
    std::fs::write(out, &clean).map_err(|e| e.to_string())?;
    println!("wrote {} bytes to {out}", clean.len());
    Ok(())
}

/// The host part of `base_url`, for the allow-list.
fn host_of(base_url: &str) -> Result<String, String> {
    let after_scheme = base_url
        .split("://")
        .nth(1)
        .ok_or("base url needs a scheme")?;
    let authority = after_scheme.split('/').next().unwrap_or("");
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    if host.is_empty() {
        return Err("base url has no host".into());
    }
    Ok(host.to_owned())
}
