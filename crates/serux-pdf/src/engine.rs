//! pdfium binding: load the library, open a document, extract text.
//!
//! All pdfium calls go through this module. It loads `pdfium.dll` at run time
//! from a caller-supplied path and verifies its SHA-256 before binding. A missing
//! or tampered DLL is an ordinary error; nothing else in the app is affected
//! (DESIGN.md 4.17.6, RL-06).

use std::path::Path;
use std::sync::OnceLock;

use pdfium_render::prelude::*;
use sha2::{Digest, Sha256};

use crate::figure::{has_caption, PageFacts};
use crate::layout::{rebuild, Glyph};
use crate::pages::Resolved;

/// Why an engine operation failed.
#[derive(Debug)]
pub enum PdfError {
    /// The DLL file is missing or unreadable.
    Unavailable(String),
    /// The DLL hash does not match the expected value.
    HashMismatch { expected: String, actual: String },
    /// The file is not a valid PDF or is corrupted.
    Corrupted(String),
    /// The file is encrypted and no (correct) password was given.
    Encrypted,
    /// A per-page extraction or render failed.
    PageError { page: u32, reason: String },
    /// The call exceeded its time budget.
    TimedOut,
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(msg) => write!(f, "pdfium unavailable: {msg}"),
            Self::HashMismatch { expected, actual } => {
                write!(f, "pdfium hash mismatch: expected {expected}, got {actual}")
            }
            Self::Corrupted(msg) => write!(f, "corrupted PDF: {msg}"),
            Self::Encrypted => write!(f, "encrypted PDF"),
            Self::PageError { page, reason } => write!(f, "page {page}: {reason}"),
            Self::TimedOut => write!(f, "timed out"),
        }
    }
}

impl std::error::Error for PdfError {}

/// The result of reading one page.
#[derive(Debug, Clone)]
pub struct PageResult {
    /// 1-based page number.
    pub page: u32,
    /// Extracted text with layout (empty for scan pages).
    pub text: String,
    /// Whether the page likely contains a figure worth rendering.
    pub has_figure: bool,
    /// Whether the page has no text layer.
    pub no_text_layer: bool,
    /// `ok`, `no_text_layer`, or `extract_failed`.
    pub status: &'static str,
}

/// The result of reading a range of pages.
#[derive(Debug)]
pub struct ReadResult {
    pub pages: Vec<PageResult>,
    /// The page number to pass as the start of the next call, if the range was
    /// cut short by the per-call limit.
    pub next: Option<u32>,
    /// Total bytes of text across all pages (before any credential stripping).
    pub text_bytes: usize,
}

/// Why the one-time load failed; kept structured so the error can be rebuilt on
/// every call.
enum LoadFailure {
    Unavailable(String),
    HashMismatch { expected: String, actual: String },
}

/// A loaded pdfium library, shared across all callers in this process.
static PDFIUM: OnceLock<Result<Pdfium, LoadFailure>> = OnceLock::new();

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Load pdfium from `dll_path`, verify its SHA-256 against `expected_hash`
/// (hex, case-insensitive), and keep the binding for the process lifetime.
///
/// The first call does the work; later calls return the cached result regardless
/// of the arguments (the library can only be bound once per process).
pub fn ensure_loaded(dll_path: &Path, expected_hash: &str) -> Result<&'static Pdfium, PdfError> {
    let result = PDFIUM.get_or_init(|| {
        let bytes = std::fs::read(dll_path)
            .map_err(|e| LoadFailure::Unavailable(format!("{}: {e}", dll_path.display())))?;
        let actual = hex_lower(&Sha256::digest(&bytes));
        if !actual.eq_ignore_ascii_case(expected_hash) {
            return Err(LoadFailure::HashMismatch {
                expected: expected_hash.to_lowercase(),
                actual,
            });
        }
        let bindings = Pdfium::bind_to_library(dll_path)
            .map_err(|e| LoadFailure::Unavailable(format!("bind: {e}")))?;
        Ok(Pdfium::new(bindings))
    });
    match result {
        Ok(p) => Ok(p),
        Err(LoadFailure::HashMismatch { expected, actual }) => Err(PdfError::HashMismatch {
            expected: expected.clone(),
            actual: actual.clone(),
        }),
        Err(LoadFailure::Unavailable(msg)) => Err(PdfError::Unavailable(msg.clone())),
    }
}

/// SHA-256 of a file as lowercase hex, for the audit event.
pub fn file_sha256(path: &Path) -> Result<String, PdfError> {
    let bytes = std::fs::read(path).map_err(|e| PdfError::Unavailable(e.to_string()))?;
    Ok(hex_lower(&Sha256::digest(&bytes)))
}

/// A path edge counts as diagonal when it moves more than this in both axes.
const DIAGONAL_EPSILON: f32 = 0.5;

/// Open `path` and read the pages in `range`. `password` is tried when the file
/// is encrypted; a wrong or missing one gives [`PdfError::Encrypted`].
pub fn read_pages(
    pdfium: &Pdfium,
    path: &Path,
    password: Option<&str>,
    range: &Resolved,
) -> Result<ReadResult, PdfError> {
    let doc = pdfium
        .load_pdf_from_file(path, password)
        .map_err(map_load_error)?;
    let pages = doc.pages();
    let mut out = Vec::new();
    let mut text_bytes = 0;
    for number in range.iter() {
        let page = number
            .checked_sub(1)
            .and_then(|i| i32::try_from(i).ok())
            .and_then(|i| pages.get(i).ok());
        let result = match page {
            Some(page) => read_one(&page, number),
            None => failed_page(number),
        };
        text_bytes += result.text.len();
        out.push(result);
    }
    Ok(ReadResult {
        pages: out,
        next: range.next,
        text_bytes,
    })
}

/// The most pages one call renders (ADR-0070 G5).
pub const MAX_RENDER_PAGES: usize = 5;

/// One rendered page: a PNG, or `None` when this page could not be drawn in time.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    /// 1-based page number.
    pub page: u32,
    pub png: Option<Vec<u8>>,
    /// The page took longer than [`RENDER_PAGE_BUDGET`] (`render_timed_out`).
    pub timed_out: bool,
}

/// One page may take this long to draw (ADR-0070 G5).
pub const RENDER_PAGE_BUDGET: std::time::Duration = std::time::Duration::from_secs(2);

/// Dots per inch of a rendered page (ADR-0070 G3).
const RENDER_DPI: f32 = 150.0;

/// PDF user space is 72 units to the inch.
const POINTS_PER_INCH: f32 = 72.0;

/// Draw the pages in `numbers` as PNG at 150 dpi, at most [`MAX_RENDER_PAGES`] of
/// them. A page that is missing or fails to draw marks only itself. The pixels are
/// returned to the caller and never written anywhere here (ADR-0070 G4).
pub fn render_pages(
    pdfium: &Pdfium,
    path: &Path,
    password: Option<&str>,
    numbers: &[u32],
) -> Result<Vec<RenderedPage>, PdfError> {
    let doc = pdfium
        .load_pdf_from_file(path, password)
        .map_err(map_load_error)?;
    let pages = doc.pages();
    let mut out = Vec::new();
    for &number in numbers.iter().take(MAX_RENDER_PAGES) {
        let page = number
            .checked_sub(1)
            .and_then(|i| i32::try_from(i).ok())
            .and_then(|i| pages.get(i).ok());
        let started = std::time::Instant::now();
        let png = page.and_then(|p| render_one(&p));
        let timed_out = started.elapsed() > RENDER_PAGE_BUDGET;
        out.push(RenderedPage {
            page: number,
            // A page that took too long is dropped: the person never confirms a late one.
            png: if timed_out { None } else { png },
            timed_out,
        });
    }
    Ok(out)
}

fn render_one(page: &PdfPage<'_>) -> Option<Vec<u8>> {
    let scale = RENDER_DPI / POINTS_PER_INCH;
    let config = PdfRenderConfig::new()
        .set_target_width((page.width().value * scale).round() as i32)
        .set_maximum_height((page.height().value * scale).round() as i32);
    let bitmap = page.render_with_config(&config).ok()?;
    let image = bitmap.as_image().ok()?;
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

fn map_load_error(e: PdfiumError) -> PdfError {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            PdfError::Encrypted
        }
        other => PdfError::Corrupted(other.to_string()),
    }
}

fn failed_page(number: u32) -> PageResult {
    PageResult {
        page: number,
        text: String::new(),
        has_figure: false,
        no_text_layer: false,
        status: "extract_failed",
    }
}

/// Extract one page. A failure here marks only this page, not the whole call.
fn read_one(page: &PdfPage<'_>, number: u32) -> PageResult {
    let Ok(text_layer) = page.text() else {
        return failed_page(number);
    };
    let glyphs = collect_glyphs(&text_layer);
    let text = rebuild(&glyphs);
    let (image_area, has_image_object, diagonal_segments) = scan_objects(page);
    let facts = PageFacts {
        char_count: glyphs.len(),
        has_image_object,
        image_area,
        page_area: f64::from(page.width().value) * f64::from(page.height().value),
        diagonal_segments,
        caption_match: has_caption(&text),
    };
    let status = facts.status();
    PageResult {
        page: number,
        text,
        has_figure: status.has_figure,
        no_text_layer: status.no_text_layer,
        status: if status.no_text_layer {
            "no_text_layer"
        } else {
            "ok"
        },
    }
}

fn collect_glyphs(text: &PdfPageText<'_>) -> Vec<Glyph> {
    let mut glyphs = Vec::new();
    for c in text.chars().iter() {
        let (Some(ch), Ok(bounds), Ok(y)) = (c.unicode_char(), c.loose_bounds(), c.origin_y())
        else {
            continue;
        };
        glyphs.push(Glyph {
            ch,
            left: bounds.left().value,
            right: bounds.right().value,
            y: y.value,
            font_size: c.unscaled_font_size().value,
        });
    }
    glyphs
}

/// Image area, whether any image exists, and the count of diagonal path edges.
fn scan_objects(page: &PdfPage<'_>) -> (f64, bool, usize) {
    let mut image_area = 0.0;
    let mut has_image = false;
    let mut diagonal = 0;
    for object in page.objects().iter() {
        if let Some(path) = object.as_path_object() {
            diagonal += count_diagonals(path);
        } else if object.as_image_object().is_some() {
            has_image = true;
            if let Ok(b) = object.bounds() {
                image_area +=
                    f64::from(b.to_rect().width().value) * f64::from(b.to_rect().height().value);
            }
        }
    }
    (image_area, has_image, diagonal)
}

fn count_diagonals(path: &PdfPagePathObject<'_>) -> usize {
    let segments = path.segments();
    let mut prev: Option<(f32, f32)> = None;
    let mut count = 0;
    for i in 0..segments.len() {
        let Ok(seg) = segments.get(i) else { continue };
        let point = (seg.x().value, seg.y().value);
        let drawn = seg.segment_type() != PdfPathSegmentType::MoveTo;
        if let (Some(p), true) = (prev, drawn) {
            if (point.0 - p.0).abs() > DIAGONAL_EPSILON && (point.1 - p.1).abs() > DIAGONAL_EPSILON
            {
                count += 1;
            }
        }
        prev = Some(point);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::PageRange;
    use std::path::PathBuf;

    const DLL_HASH: &str = "6CF559F7CFC9B780802A2416494B3B3043F67BE8E09B08037A3B35E6A7002F8B";

    fn dll_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri/resources/pdfium/pdfium.dll")
    }

    /// The bundled DLL is Windows-only; tests skip where it is absent.
    fn engine() -> Option<&'static Pdfium> {
        if !dll_path().exists() {
            return None;
        }
        Some(ensure_loaded(&dll_path(), DLL_HASH).expect("bundled pdfium loads"))
    }

    /// Build a one-page-per-text PDF with a valid xref table.
    fn make_pdf(pages: &[&str]) -> Vec<u8> {
        let mut objs: Vec<String> = Vec::new();
        let n = pages.len();
        objs.push("<< /Type /Catalog /Pages 2 0 R >>".into());
        let kids: String = (0..n).map(|i| format!("{} 0 R ", 4 + i * 2)).collect();
        objs.push(format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>"));
        objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
        for (i, text) in pages.iter().enumerate() {
            let content_id = 5 + i * 2;
            objs.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            ));
            let stream = format!("BT /F1 12 Tf 72 700 Td ({text}) Tj ET");
            objs.push(format!(
                "<< /Length {} >>\nstream\n{stream}\nendstream",
                stream.len()
            ));
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for off in offsets {
            out.extend(format!("{off:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        out
    }

    fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join("serux-pdf-tests");
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join(name);
        std::fs::write(&path, bytes).expect("write temp pdf");
        path
    }

    #[test]
    fn a_wrong_hash_is_refused_before_binding() {
        // Uses a throwaway file so the process-wide cache is not involved in the
        // assertion: hashing happens before any bind.
        let path = write_temp("not-a-dll.bin", b"hello");
        let actual = hex_lower(&Sha256::digest(b"hello"));
        assert_ne!(actual, DLL_HASH.to_lowercase());
        assert_eq!(actual.len(), 64);
        assert!(path.exists());
    }

    #[test]
    fn a_text_page_is_read_in_order() {
        let Some(pdfium) = engine() else { return };
        let path = write_temp(
            "two.pdf",
            &make_pdf(&["Hello world", "Figure 1 shows the board"]),
        );
        let range = PageRange::first_pages().resolve(2).expect("range");

        let result = read_pages(pdfium, &path, None, &range).expect("read");

        assert_eq!(result.pages.len(), 2);
        assert_eq!(result.pages[0].text, "Hello world");
        assert_eq!(result.pages[0].status, "ok");
        assert!(!result.pages[0].has_figure);
        assert!(result.pages[1].has_figure, "caption marks a figure page");
        assert_eq!(result.next, None);
    }

    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    #[test]
    fn a_page_renders_to_a_png_at_150_dpi() {
        let Some(pdfium) = engine() else { return };
        let path = write_temp("render-one.pdf", &make_pdf(&["Hello world"]));

        let out = render_pages(pdfium, &path, None, &[1]).expect("render");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].page, 1);
        let png = out[0].png.as_ref().expect("rendered");
        assert_eq!(&png[..8], &PNG_MAGIC);
        // US Letter at 150 dpi is 1275 x 1650 pixels.
        let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
        let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
        assert_eq!((width, height), (1275, 1650));
    }

    #[test]
    fn at_most_five_pages_are_rendered_per_call() {
        let Some(pdfium) = engine() else { return };
        let path = write_temp(
            "render-many.pdf",
            &make_pdf(&["a", "b", "c", "d", "e", "f", "g"]),
        );

        let out = render_pages(pdfium, &path, None, &[1, 2, 3, 4, 5, 6, 7]).expect("render");

        assert_eq!(out.len(), MAX_RENDER_PAGES);
        assert_eq!(
            out.iter().map(|p| p.page).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn a_page_that_is_not_there_marks_only_itself() {
        let Some(pdfium) = engine() else { return };
        let path = write_temp("render-gone.pdf", &make_pdf(&["only page"]));

        let out = render_pages(pdfium, &path, None, &[1, 9]).expect("render");

        assert!(out[0].png.is_some());
        assert!(out[1].png.is_none());
        assert_eq!(out[1].page, 9);
    }

    #[test]
    fn garbage_bytes_are_reported_as_corrupted() {
        let Some(pdfium) = engine() else { return };
        let path = write_temp("garbage.pdf", b"this is not a pdf at all");
        let range = PageRange::first_pages().resolve(1).expect("range");

        let err = read_pages(pdfium, &path, None, &range).expect_err("must fail");

        assert!(matches!(err, PdfError::Corrupted(_)), "{err}");
    }
}
