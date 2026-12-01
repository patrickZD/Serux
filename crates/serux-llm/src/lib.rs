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
mod openai;
mod openai_stream;
mod profile;
mod record;
mod sse;

pub use adapter::{Adapter, AdapterCapabilities, Io, ModelStream, TurnRequest};
pub use anthropic::{AnthropicAdapter, AnthropicConfig};
pub use http::{HttpTransport, TransportOptions};
pub use mock::{Reply, ScriptedAdapter};
pub use model::{
    ContentBlock, Egress, History, ImageBlock, KeyProvider, LlmError, Opaque, RedactError,
    Redacted, Redactor, RefusalDetails, Role, SecretKey, StopReason, StreamEvent, ToolDef, Usage,
    WireMessage,
};
pub use openai::{OpenAiAdapter, OpenAiConfig, ToolSupport};
pub use profile::{supported_efforts, Effort};
pub use record::sanitize_recording;

#[cfg(test)]
mod image_tests;
