//! Agent loop, tools, context, redaction, knowledge packs. See DESIGN.md section 4.2.

pub mod redact;

pub use redact::{
    build_redactor, is_vault_error, Category, CustomMap, RedactStats, RedactorConfig,
    RedactorSource, TextRedactor,
};
