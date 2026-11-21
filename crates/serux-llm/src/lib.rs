//! Model endpoint adapters and SSE parsing. See DESIGN.md section 4.10.
//!
//! The adapter set is closed (Anthropic, OpenAI-compatible, scripted), so it is
//! an enum, not a trait object (ADR-0043 D-J). Text that leaves for an endpoint
//! is always a [`Redacted`], which callers cannot build from raw strings
//! (ADR-0043 D-E).

mod adapter;
#[allow(dead_code)] // HttpTransport calls the request builder in T49c; drop the allow there.
mod anthropic;
mod anthropic_stream;
mod http;
mod mock;
mod model;
mod profile;
mod sse;

pub use adapter::{Adapter, AdapterCapabilities, Io, ModelStream, OpenAiAdapter, TurnRequest};
pub use anthropic::{AnthropicAdapter, AnthropicConfig, Compat};
pub use http::HttpTransport;
pub use mock::ScriptedAdapter;
pub use model::{
    ContentBlock, Egress, History, KeyProvider, LlmError, Opaque, RedactError, Redacted, Redactor,
    Role, SecretKey, StopReason, StreamEvent, ToolDef, Usage, WireMessage,
};
pub use profile::Effort;
