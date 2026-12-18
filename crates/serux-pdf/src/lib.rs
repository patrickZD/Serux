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

pub use engine::{ensure_loaded, read_pages, PdfError};
pub use figure::{has_caption, PageFacts, PageStatus};
pub use layout::{rebuild, Glyph};
pub use pages::{PageRange, PageRangeError, Resolved, MAX_PAGES_PER_CALL};

/// What an attached PDF looks like before any page is read (DESIGN.md 4.17.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfFacts {
    pub pages: u32,
    pub encrypted: bool,
}

/// Open the file just long enough to count its pages and see whether it is
/// encrypted. No text is extracted here.
pub fn probe(
    pdfium: &pdfium_render::prelude::Pdfium,
    path: &std::path::Path,
) -> Result<PdfFacts, PdfError> {
    probe_with(pdfium, path, None)
}

/// Like [`probe`], with the password to try. A wrong or missing password on an
/// encrypted file answers `encrypted: true` and no page count.
pub fn probe_with(
    pdfium: &pdfium_render::prelude::Pdfium,
    path: &std::path::Path,
    password: Option<&str>,
) -> Result<PdfFacts, PdfError> {
    match pdfium.load_pdf_from_file(path, password) {
        Ok(doc) => {
            let pages = doc.pages().len() as u32;
            Ok(PdfFacts {
                pages,
                encrypted: false,
            })
        }
        Err(pdfium_render::prelude::PdfiumError::PdfiumLibraryInternalError(
            pdfium_render::prelude::PdfiumInternalError::PasswordError,
        )) => Ok(PdfFacts {
            pages: 0,
            encrypted: true,
        }),
        Err(e) => Err(PdfError::Corrupted(e.to_string())),
    }
}
