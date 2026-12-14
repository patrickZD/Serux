//! Reading PDF files for the `read_pdf` tool (DESIGN.md 4.17.6, ADR-0070).
//!
//! The pure parts live here and are tested on plain data: the page-range syntax
//! and the layout rebuild. Only `engine` touches pdfium, and it loads the
//! library at run time, so a missing `pdfium.dll` is an ordinary error and the
//! rest of the app is not affected.

pub mod engine;
pub mod figure;
pub mod layout;
pub mod pages;

pub use figure::{has_caption, PageFacts, PageStatus};
pub use layout::{rebuild, Glyph};
pub use pages::{PageRange, PageRangeError, Resolved, MAX_PAGES_PER_CALL};
