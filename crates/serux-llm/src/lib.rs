//! Model endpoint adapters and SSE parsing. See DESIGN.md section 4.10.
//!
//! The adapter set is closed (Anthropic, OpenAI-compatible, scripted), so it is
//! an enum, not a trait object (ADR-0043 D-J). Text that leaves for an endpoint
//! is always a [`Redacted`], which callers cannot build from raw strings
//! (ADR-0043 D-E).

mod adapter;
mod anthropic;
mod anthropic_stream;
mod http;
mod mock;
mod model;
#[allow(dead_code)] // Wired into the replay pipe and the adapter in T50a and T50b.
mod openai_stream;
mod profile;
mod record;
mod sse;

pub use adapter::{Adapter, AdapterCapabilities, Io, ModelStream, OpenAiAdapter, TurnRequest};
pub use anthropic::{AnthropicAdapter, AnthropicConfig, Compat};
pub use http::{HttpTransport, TransportOptions};
pub use mock::ScriptedAdapter;
pub use model::{
    ContentBlock, Egress, History, KeyProvider, LlmError, Opaque, RedactError, Redacted, Redactor,
    Role, SecretKey, StopReason, StreamEvent, ToolDef, Usage, WireMessage,
};
pub use profile::Effort;
pub use record::sanitize_recording;
