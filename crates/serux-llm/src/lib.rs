//! Model endpoint adapters and SSE parsing. See DESIGN.md section 4.10.
//!
//! The adapter set is closed (Anthropic, OpenAI-compatible, scripted), so it is
//! an enum, not a trait object (ADR-0043 D-J). Text that leaves for an endpoint
//! is always a [`Redacted`], which callers cannot build from raw strings
//! (ADR-0043 D-E).

mod adapter;
mod http;
mod mock;
mod model;
// T49b wires the parser into the Anthropic adapter; drop the allow there.
#[allow(dead_code)]
mod sse;

pub use adapter::{
    Adapter, AdapterCapabilities, AnthropicAdapter, Io, ModelStream, OpenAiAdapter, TurnRequest,
};
pub use http::HttpTransport;
pub use mock::ScriptedAdapter;
pub use model::{
    ContentBlock, Egress, History, KeyProvider, LlmError, Opaque, RedactError, Redacted, Redactor,
    Role, SecretKey, StopReason, StreamEvent, Usage, WireMessage,
};
