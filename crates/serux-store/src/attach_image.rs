//! Images the FAE attached to a message (DESIGN.md 4.17.5, ADR-0063).
//!
//! The type comes from the first bytes only, never from the file name or the
//! type the system reports. Rust reads the whole image (at most
//! `MAX_IMAGE_BYTES`) and holds it under the owner key of its tab; the window
//! gets a token and, through a command that checks the owner, the pixels.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::attach::{base_name, AttachError, AttachRegistry, ReadError};

/// The most bytes one image may have (`<IMAGE_MAX_BYTES>`, 5 MiB).
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
/// The most images one message may carry (`<IMAGE_MAX_COUNT>`).
pub const MAX_IMAGES: usize = 4;
/// What one image counts for in the context budget when its size is unknown,
/// and the most it ever counts for (`<IMAGE_TOKENS_MAX>`).
pub const IMAGE_TOKENS_MAX: u64 = 1600;
/// How many first bytes decide the type and, for most types, the size.
const HEADER_BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Webp,
    Gif,
}

impl ImageKind {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
        }
    }
}

/// The type of an image from its first bytes, or `None`.
pub fn detect(head: &[u8]) -> Option<ImageKind> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(ImageKind::Png)
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some(ImageKind::Jpeg)
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some(ImageKind::Gif)
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()) {
        Some(ImageKind::Webp)
    } else {
        None
    }
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_le_bytes(
        b.get(at..at + 2)?.try_into().ok()?,
    )))
}

fn le24(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at + 3)?;
    Some(u32::from(s[0]) | u32::from(s[1]) << 8 | u32::from(s[2]) << 16)
}

fn webp_size(b: &[u8]) -> Option<(u32, u32)> {
    match b.get(12..16)? {
        b"VP8 " => Some((le16(b, 26)? & 0x3fff, le16(b, 28)? & 0x3fff)),
        b"VP8L" => {
            let bits = u32::from_le_bytes(b.get(21..25)?.try_into().ok()?);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((le24(b, 24)? + 1, le24(b, 27)? + 1)),
        _ => None,
    }
}

/// Walk the JPEG markers to the first start-of-frame segment.
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while at + 4 <= b.len() {
        if b[at] != 0xff {
            return None;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([b[at + 2], b[at + 3]]));
        let is_frame = (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_frame {
            return Some((be16(b, at + 7)?, be16(b, at + 5)?));
        }
        at += 2 + length;
    }
    None
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(
        b.get(at..at + 2)?.try_into().ok()?,
    )))
}

/// Width and height from the header, when they can be read cheaply.
pub fn dimensions(kind: ImageKind, bytes: &[u8]) -> Option<(u32, u32)> {
    let size = match kind {
        ImageKind::Png => (be32(bytes, 16)?, be32(bytes, 20)?),
        ImageKind::Gif => (le16(bytes, 6)?, le16(bytes, 8)?),
        ImageKind::Webp => webp_size(bytes)?,
        ImageKind::Jpeg => jpeg_size(bytes)?,
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Tokens an image counts for in the context budget: `ceil(w * h / 750)`,
/// at most `IMAGE_TOKENS_MAX`; a flat `IMAGE_TOKENS_MAX` when the size is unknown.
pub fn token_estimate(size: Option<(u32, u32)>) -> u64 {
    match size {
        Some((w, h)) => (u64::from(w) * u64::from(h))
            .div_ceil(750)
            .clamp(1, IMAGE_TOKENS_MAX),
        None => IMAGE_TOKENS_MAX,
    }
}

impl ImageInfo {
    /// What this image counts for in the context budget.
    pub fn tokens(&self) -> u64 {
        token_estimate(self.width.zip(self.height))
    }
}

/// Lowercase hex SHA-256.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// What the window and the message get for an image. No path, no pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub token: String,
    pub name: String,
    pub bytes: u64,
    pub media_type: &'static str,
    pub sha256: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// One page of a PDF drawn as a PNG (ADR-0070 G3): its facts and the pixels in
/// base64, made in memory. Nothing is written to disk and nothing is registered;
/// the token names the PDF and the page. `None` for bytes that are not a PNG.
pub fn page_image(pdf_token: &str, page: u32, png: &[u8]) -> Option<(ImageInfo, String)> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    let kind = detect(png.get(..HEADER_BYTES.min(png.len()))?)?;
    if kind != ImageKind::Png {
        return None;
    }
    let size = dimensions(kind, png);
    let info = ImageInfo {
        token: format!("{pdf_token}-p{page}"),
        name: format!("page-{page}.png"),
        bytes: png.len() as u64,
        media_type: kind.media_type(),
        sha256: sha256_hex(png),
        width: size.map(|s| s.0),
        height: size.map(|s| s.1),
    };
    Some((info, STANDARD.encode(png)))
}

/// An image held for one tab.
pub(crate) struct ImageEntry {
    pub(crate) key: String,
    pub(crate) info: ImageInfo,
    pub(crate) data: Arc<Vec<u8>>,
    pub(crate) audited: std::collections::HashSet<String>,
}

/// The pixels of an image and what they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    pub media_type: &'static str,
    pub bytes: Arc<Vec<u8>>,
}

/// The first bytes of a file, or `None` for a file that cannot be read.
pub fn read_header(path: &Path) -> Option<Vec<u8>> {
    let mut head = Vec::with_capacity(HEADER_BYTES);
    File::open(path)
        .ok()?
        .take(HEADER_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    Some(head)
}

impl AttachRegistry {
    /// Attach the image at `path` for the tab `key`. The size is checked on
    /// the file before a byte of it is read.
    pub fn register_image(
        &self,
        path: &Path,
        key: &str,
        kind: ImageKind,
    ) -> Result<ImageInfo, AttachError> {
        let real = std::fs::canonicalize(path).map_err(|_| AttachError::Unreadable)?;
        let meta = std::fs::metadata(&real).map_err(|_| AttachError::Unreadable)?;
        if meta.len() > MAX_IMAGE_BYTES {
            return Err(AttachError::ImageTooLarge);
        }
        let mut data = Vec::new();
        File::open(&real)
            .map_err(|_| AttachError::Unreadable)?
            .take(MAX_IMAGE_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|_| AttachError::Unreadable)?;
        if data.len() as u64 > MAX_IMAGE_BYTES {
            return Err(AttachError::ImageTooLarge);
        }
        // The first bytes are read again from what was read, so a file that
        // changed between the two reads cannot be a different type.
        if detect(&data) != Some(kind) {
            return Err(AttachError::Unreadable);
        }
        let size = dimensions(kind, &data);
        let info = ImageInfo {
            token: self.new_token(),
            name: base_name(&real),
            bytes: data.len() as u64,
            media_type: kind.media_type(),
            sha256: sha256_hex(&data),
            width: size.map(|s| s.0),
            height: size.map(|s| s.1),
        };
        self.images().insert(
            info.token.clone(),
            ImageEntry {
                key: key.to_owned(),
                info: info.clone(),
                data: Arc::new(data),
                audited: std::collections::HashSet::new(),
            },
        );
        Ok(info)
    }

    /// Keep one drawn page of a PDF for the tab `key`, in memory only, so the
    /// confirmation card can show it as a thumbnail through the same command as
    /// any image (ADR-0070 G3). It is not a file the person attached: no path, and
    /// the limits on attached images do not count it. The tab's closing or the
    /// card's release lets go of it.
    pub fn hold_page_image(&self, info: &ImageInfo, png: Vec<u8>, key: &str) {
        self.images().insert(
            info.token.clone(),
            ImageEntry {
                key: key.to_owned(),
                info: info.clone(),
                data: Arc::new(png),
                audited: std::collections::HashSet::new(),
            },
        );
    }

    /// Let go of the drawn pages of the PDF `pdf_token` that tab `key` holds.
    /// A page of another PDF or of another tab stays.
    pub fn forget_page_images(&self, pdf_token: &str, key: &str) {
        let prefix = format!("{pdf_token}-p");
        self.images()
            .retain(|token, e| !(e.key == key && token.starts_with(&prefix)));
    }

    /// The facts of an image of tab `key`; anything else is `Gone`.
    pub fn image_info(&self, token: &str, key: &str) -> Result<ImageInfo, ReadError> {
        self.images()
            .get(token)
            .filter(|e| e.key == key)
            .map(|e| e.info.clone())
            .ok_or(ReadError::Gone)
    }

    /// The pixels of an image of tab `key`; anything else is `Gone`.
    pub fn image_data(&self, token: &str, key: &str) -> Result<ImageData, ReadError> {
        self.images()
            .get(token)
            .filter(|e| e.key == key)
            .map(|e| ImageData {
                media_type: e.info.media_type,
                bytes: e.data.clone(),
            })
            .ok_or(ReadError::Gone)
    }

    /// The image as the request wants it: its facts and the pixels in base64.
    /// Only the owner tab gets it; anything else is `Gone`.
    pub fn image_base64(&self, token: &str, key: &str) -> Result<(ImageInfo, String), ReadError> {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine as _;
        let map = self.images();
        let entry = map
            .get(token)
            .filter(|e| e.key == key)
            .ok_or(ReadError::Gone)?;
        Ok((entry.info.clone(), STANDARD.encode(entry.data.as_slice())))
    }

    /// Drop an image the person removed from the message.
    pub fn forget_image(&self, token: &str, key: &str) {
        let mut map = self.images();
        if map.get(token).is_some_and(|e| e.key == key) {
            map.remove(token);
        }
    }
}

#[cfg(test)]
#[path = "attach_image_tests.rs"]
mod tests;
