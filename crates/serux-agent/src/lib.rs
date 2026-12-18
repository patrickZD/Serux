//! Agent loop, tools, context, redaction, knowledge packs. See DESIGN.md section 4.2.

pub mod actions;
#[cfg(test)]
mod answers_tests;
pub mod aside;
mod assistant;
pub mod budget;
pub mod console_actions;
pub mod conversation;
#[cfg(test)]
mod conversation_tests;
pub mod events;
pub mod file_ref;
pub mod followups;
#[cfg(test)]
mod invariants;
pub mod ports;
pub mod prompt;
pub mod question;
pub mod redact;
pub mod reduce;
#[cfg(test)]
mod reduce_tests;
pub mod resume;
#[cfg(test)]
mod resume_tests;
pub mod sink;
pub mod skill_context;
#[cfg(test)]
mod skill_context_tests;
pub mod skill_draft;
mod skill_load;
pub mod skills;
pub mod state;
pub mod suggest;
#[cfg(test)]
#[cfg(test)]
mod testkit;
mod tool_loop;
#[cfg(test)]
mod tool_loop_tests;
pub mod tools;
mod turn;
pub mod web;

pub use conversation::{
    Conversation, OpError, ResumeError, ResumeOutcome, Snapshot, ToolScope, LARGE_SEND_BYTES,
};
pub use events::{AiEvent, Card, EventBody, Item, Reference};
pub use redact::{
    build_redactor, is_vault_error, Category, CustomMap, RedactStats, RedactorConfig,
    RedactorSource, TextRedactor,
};
pub use reduce::reduce;
pub use state::{
    Control, EndpointRef, Phase, Queued, QueuedView, State, Step, TurnStep, UserInput,
};
pub use zeroize::Zeroizing;
