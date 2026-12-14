//! Files the FAE attached to a message (DESIGN.md 4.17.5, ADR-0064).
//!
//! Rust holds the file; the window and the model get a token. A path enters
//! only through `register`, and the callers of `register` are the file dialog
//! and the drag-drop handler, so a path is read only because the person chose
//! it. Nothing here takes a path from a token's holder.
//!
//! Reads seek to a sparse line index and read forward: the file is never
//! loaded whole, and a file that changed since it was attached is not read.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::attach_image::{detect, read_header, ImageEntry, ImageInfo};
use crate::attach_io::{self as attach_io, Lines};

/// The most bytes one file may have (`<ATTACH_MAX_BYTES>`, 128 MiB).
pub const MAX_ATTACH_BYTES: u64 = 128 * 1024 * 1024;
/// Lines of a file's start that go into the message (`<ATTACH_HEAD_LINES>`).
pub const HEAD_LINES: usize = 40;
/// The most bytes of those lines.
pub const HEAD_BYTES: usize = 8 * 1024;
/// One index entry per this many lines.
pub const INDEX_STEP: u64 = 1000;
/// The most bytes of one line a read returns.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// How much of the start decides text from binary.
pub const SNIFF_BYTES: usize = 64 * 1024;
/// The longest name given out, in characters.
pub const MAX_NAME_CHARS: usize = 128;

/// Why a path is not attached. Fixed: never the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachError {
    Directory,
    Image,
    /// More than `MAX_IMAGE_BYTES`, found before the image was read.
    ImageTooLarge,
    Binary,
    TooLarge,
    Empty,
    Unreadable,
}

/// A read that cannot be answered. One case on purpose: an unknown token, a
/// token of another conversation, a file that changed and a file that is gone
/// all say the same thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    Gone,
    Cancelled,
}

/// What the window and the message get for a file. No path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub token: String,
    pub name: String,
    pub size: u64,
    pub lines: u64,
    pub head: Vec<String>,
}

/// Lines read from a file, numbered from 1 at `first`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slice {
    pub first: u64,
    pub lines: Vec<String>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub line: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub more: bool,
}

struct Entry {
    path: PathBuf,
    name: String,
    size: u64,
    mtime: SystemTime,
    lines: u64,
    /// Byte offset of line `k * INDEX_STEP` (0-based) at `index[k]`.
    index: Vec<u64>,
    key: String,
    /// The conversations in whose audit log the file has been written.
    audited: std::collections::HashSet<String>,
}

/// A registered PDF.
struct PdfEntry {
    path: PathBuf,
    name: String,
    size: u64,
    mtime: SystemTime,
    pages: u32,
    encrypted: bool,
    key: String,
}

/// What the app gets when a PDF is registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfInfo {
    pub token: String,
    pub name: String,
    pub size: u64,
    pub pages: u32,
    pub encrypted: bool,
}

/// The files attached while the app runs. In memory only.
#[derive(Default)]
pub struct AttachRegistry {
    entries: Mutex<HashMap<String, Entry>>,
    pub(crate) images: Mutex<HashMap<String, ImageEntry>>,
    pdfs: Mutex<HashMap<String, PdfEntry>>,
    serial: AtomicU64,
}

/// Where a read starts and what the file must still look like.
struct Located {
    path: PathBuf,
    size: u64,
    mtime: SystemTime,
    total: u64,
    /// Offset of the indexed line at or before the wanted one, and how many
    /// lines to skip from there.
    offset: u64,
    skip: u64,
}

/// What registering a path made: a text file, an image, or a PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attached {
    File(Info),
    Image(ImageInfo),
    Pdf(PdfInfo),
}

impl AttachRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn images(&self) -> std::sync::MutexGuard<'_, HashMap<String, ImageEntry>> {
        self.images.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Attach the path as a PDF when its first bytes say so, as an image when
    /// its header says so, or else as a text file (DESIGN.md 4.17.6). The type
    /// is decided by the bytes, never by the name.
    pub fn register_attachment(&self, path: &Path, key: &str) -> Result<Attached, AttachError> {
        let real = std::fs::canonicalize(path).map_err(|_| AttachError::Unreadable)?;
        // PDF detection: first 5 bytes are `%PDF-`.
        if is_pdf(&real) {
            return self.register_pdf(&real, key).map(Attached::Pdf);
        }
        let kind = std::fs::metadata(&real)
            .ok()
            .filter(|m| m.is_file())
            .and_then(|_| read_header(&real))
            .and_then(|head| detect(&head));
        match kind {
            Some(kind) => self.register_image(&real, key, kind).map(Attached::Image),
            None => self.register(path, key).map(Attached::File),
        }
    }

    fn pdfs(&self) -> std::sync::MutexGuard<'_, HashMap<String, PdfEntry>> {
        self.pdfs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Attach a PDF for the conversation `key`. Pages and encryption are not
    /// known here (no pdfium in this crate): the app fills them in with
    /// `set_pdf_facts` after probing the file (DESIGN.md 4.17.6).
    fn register_pdf(&self, real: &Path, key: &str) -> Result<PdfInfo, AttachError> {
        let meta = std::fs::metadata(real).map_err(|_| AttachError::Unreadable)?;
        if !meta.is_file() {
            return Err(AttachError::Unreadable);
        }
        if meta.len() > MAX_ATTACH_BYTES {
            return Err(AttachError::TooLarge);
        }
        let mtime = meta.modified().map_err(|_| AttachError::Unreadable)?;
        let info = PdfInfo {
            token: self.new_token(),
            name: base_name(real),
            size: meta.len(),
            pages: 0,
            encrypted: false,
        };
        self.pdfs().insert(
            info.token.clone(),
            PdfEntry {
                path: real.to_path_buf(),
                name: info.name.clone(),
                size: info.size,
                mtime,
                pages: 0,
                encrypted: false,
                key: key.to_owned(),
            },
        );
        Ok(info)
    }

    /// Record the page count and whether the PDF is encrypted, as probed by the app.
    pub fn set_pdf_facts(&self, token: &str, pages: u32, encrypted: bool) {
        if let Some(entry) = self.pdfs().get_mut(token) {
            entry.pages = pages;
            entry.encrypted = encrypted;
        }
    }

    /// The facts of a PDF of conversation `key`. A token that is unknown, of
    /// another conversation, or whose file changed or is gone is `Gone`.
    pub fn pdf_info(&self, token: &str, key: &str) -> Result<PdfInfo, ReadError> {
        let guard = self.pdfs();
        let entry = guard
            .get(token)
            .filter(|e| e.key == key)
            .ok_or(ReadError::Gone)?;
        let meta = std::fs::metadata(&entry.path).map_err(|_| ReadError::Gone)?;
        if meta.len() != entry.size || meta.modified().ok() != Some(entry.mtime) {
            return Err(ReadError::Gone);
        }
        Ok(PdfInfo {
            token: token.to_owned(),
            name: entry.name.clone(),
            size: entry.size,
            pages: entry.pages,
            encrypted: entry.encrypted,
        })
    }

    /// The path of a PDF for the app's own reader, under the same checks as
    /// `pdf_info`. Never handed to the window or the model.
    pub fn pdf_path(&self, token: &str, key: &str) -> Result<PathBuf, ReadError> {
        self.pdf_info(token, key)?;
        let guard = self.pdfs();
        guard
            .get(token)
            .map(|e| e.path.clone())
            .ok_or(ReadError::Gone)
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        // A panic elsewhere must not lock the registry up for good.
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Attach the file at `path` for the conversation `key`.
    pub fn register(&self, path: &Path, key: &str) -> Result<Info, AttachError> {
        let real = std::fs::canonicalize(path).map_err(|_| AttachError::Unreadable)?;
        let meta = std::fs::metadata(&real).map_err(|_| AttachError::Unreadable)?;
        if meta.is_dir() {
            return Err(AttachError::Directory);
        }
        if !meta.is_file() {
            return Err(AttachError::Unreadable);
        }
        if meta.len() > MAX_ATTACH_BYTES {
            return Err(AttachError::TooLarge);
        }
        if meta.len() == 0 {
            return Err(AttachError::Empty);
        }
        let mtime = meta.modified().map_err(|_| AttachError::Unreadable)?;
        let open = || File::open(&real).map_err(|_| AttachError::Unreadable);
        attach_io::sniff(&mut open()?)?;
        let scanned = attach_io::scan(open()?).map_err(|_| AttachError::Unreadable)?;
        let head = attach_io::head(open()?).map_err(|_| AttachError::Unreadable)?;
        let info = Info {
            token: self.new_token(),
            name: base_name(path),
            size: meta.len(),
            lines: scanned.lines,
            head,
        };
        self.entries().insert(
            info.token.clone(),
            Entry {
                path: real,
                name: info.name.clone(),
                size: info.size,
                mtime,
                lines: scanned.lines,
                index: scanned.index,
                key: key.to_owned(),
                audited: std::collections::HashSet::new(),
            },
        );
        Ok(info)
    }

    /// Whether this is the first time `token` goes out in `conversation`, and if
    /// so, remember it. An unknown token is never first: nothing is audited for it.
    pub fn first_audit(&self, token: &str, conversation: &str) -> bool {
        if let Some(image) = self.images().get_mut(token) {
            return image.audited.insert(conversation.to_owned());
        }
        self.entries()
            .get_mut(token)
            .is_some_and(|e| e.audited.insert(conversation.to_owned()))
    }

    /// Take the note back, after the audit write failed, so a retry writes it.
    pub fn forget_audit(&self, token: &str, conversation: &str) {
        if let Some(image) = self.images().get_mut(token) {
            image.audited.remove(conversation);
        }
        if let Some(entry) = self.entries().get_mut(token) {
            entry.audited.remove(conversation);
        }
    }

    /// 128 random bits as hex. `RandomState` is seeded by the operating
    /// system; the counter, the clock and the process id are mixed in so two
    /// tokens never repeat. Nothing else is needed to make one unguessable.
    pub(crate) fn new_token(&self) -> String {
        use std::hash::{BuildHasher, Hasher};
        let n = self.serial.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        (0..2_u8)
            .map(|salt| {
                let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
                hasher.write_u64(n);
                hasher.write_u128(nanos);
                hasher.write_u32(std::process::id());
                hasher.write_u8(salt);
                format!("{:016x}", hasher.finish())
            })
            .collect()
    }

    /// The entry of a token for `key`, checked against the file on disk.
    fn locate(&self, token: &str, key: &str, from_line: u64) -> Result<Located, ReadError> {
        let found = {
            let map = self.entries();
            let entry = map
                .get(token)
                .filter(|e| e.key == key)
                .ok_or(ReadError::Gone)?;
            let block = from_line.saturating_sub(1) / INDEX_STEP;
            let at = usize::try_from(block).map_err(|_| ReadError::Gone)?;
            Located {
                path: entry.path.clone(),
                size: entry.size,
                mtime: entry.mtime,
                total: entry.lines,
                offset: entry.index.get(at).copied().unwrap_or(0),
                skip: from_line.saturating_sub(1) - block * INDEX_STEP,
            }
        };
        let meta = std::fs::metadata(&found.path).map_err(|_| ReadError::Gone)?;
        let same = meta.len() == found.size && meta.modified().ok() == Some(found.mtime);
        if same {
            Ok(found)
        } else {
            Err(ReadError::Gone)
        }
    }

    /// The facts of a token again, with the start of the file read now.
    pub fn info(&self, token: &str, key: &str) -> Result<Info, ReadError> {
        let at = self.locate(token, key, 1)?;
        let file = File::open(&at.path).map_err(|_| ReadError::Gone)?;
        let head = attach_io::head(file).map_err(|_| ReadError::Gone)?;
        let name = self.entries().get(token).map(|e| e.name.clone());
        Ok(Info {
            token: token.to_owned(),
            name: name.ok_or(ReadError::Gone)?,
            size: at.size,
            lines: at.total,
            head,
        })
    }

    /// `count` lines from line `from_line` (1-based).
    pub fn read(
        &self,
        token: &str,
        key: &str,
        from_line: u64,
        count: usize,
    ) -> Result<Slice, ReadError> {
        let from = from_line.max(1);
        let at = self.locate(token, key, from)?;
        let mut file = File::open(&at.path).map_err(|_| ReadError::Gone)?;
        file.seek(SeekFrom::Start(at.offset))
            .map_err(|_| ReadError::Gone)?;
        let mut lines = Lines::new(BufReader::new(file));
        let gone = |_| ReadError::Gone;
        for _ in 0..at.skip {
            if lines.next_line().map_err(gone)?.is_none() {
                break;
            }
        }
        let mut out = Vec::new();
        while out.len() < count {
            match lines.next_line().map_err(gone)? {
                Some(raw) => out.push(raw.text()),
                None => break,
            }
        }
        Ok(Slice {
            first: from,
            lines: out,
            total: at.total,
        })
    }

    /// The lines that contain `pattern` (literal text), first `max_hits` of
    /// them. `stop` is asked now and then.
    pub fn search(
        &self,
        token: &str,
        key: &str,
        pattern: &str,
        max_hits: usize,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<Found, ReadError> {
        let at = self.locate(token, key, 1)?;
        let file = File::open(&at.path).map_err(|_| ReadError::Gone)?;
        let mut lines = Lines::new(BufReader::with_capacity(64 * 1024, file));
        let (mut hits, mut number, mut more) = (Vec::new(), 0_u64, false);
        while let Some(raw) = lines.next_line().map_err(|_| ReadError::Gone)? {
            number += 1;
            if number % 4096 == 0 && stop() {
                return Err(ReadError::Cancelled);
            }
            if !attach_io::contains(&raw.kept, pattern.as_bytes()) {
                continue;
            }
            if hits.len() == max_hits {
                more = true;
                break;
            }
            hits.push(Hit {
                line: number,
                text: raw.text(),
            });
        }
        Ok(Found { hits, more })
    }
}

/// The name shown for a path: its last part, cleaned and cut.
pub fn base_name(path: &Path) -> String {
    let last = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let clean: String = last
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .collect();
    let clean: String = clean.trim().chars().take(MAX_NAME_CHARS).collect();
    if clean.is_empty() {
        "file".to_owned()
    } else {
        clean
    }
}

#[cfg(test)]
#[path = "attach_tests.rs"]
mod tests;

/// Whether the file starts with `%PDF-` (the bytes decide, never the name).
fn is_pdf(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0_u8; 5];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"%PDF-"
}
