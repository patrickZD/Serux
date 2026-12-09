//! Streaming reads for `attach`: a scan that counts lines and keeps a sparse
//! offset index, a line reader that caps each line, and the content sniff.
//! Nothing here holds more than one buffer and one capped line.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};

use crate::attach::{AttachError, HEAD_BYTES, HEAD_LINES, INDEX_STEP, MAX_LINE_BYTES, SNIFF_BYTES};

const CHUNK: usize = 64 * 1024;

/// The line count and the offset of every `INDEX_STEP`-th line.
pub(crate) struct Scan {
    pub lines: u64,
    pub index: Vec<u64>,
}

/// One pass over the file. `index[k]` is the byte offset of line `k * INDEX_STEP`
/// (0-based), so a read can seek near its line and read forward.
pub(crate) fn scan(file: File) -> io::Result<Scan> {
    let mut reader = BufReader::with_capacity(CHUNK, file);
    let mut index = vec![0_u64];
    let (mut offset, mut newlines) = (0_u64, 0_u64);
    let mut last = b'\n';
    loop {
        let buf = reader.fill_buf()?;
        let Some(&end) = buf.last() else { break };
        for (i, byte) in buf.iter().enumerate() {
            if *byte == b'\n' {
                newlines += 1;
                if newlines % INDEX_STEP == 0 {
                    index.push(offset + i as u64 + 1);
                }
            }
        }
        last = end;
        let n = buf.len();
        offset += n as u64;
        reader.consume(n);
    }
    let partial = u64::from(offset > 0 && last != b'\n');
    Ok(Scan {
        lines: newlines + partial,
        index,
    })
}

/// More NUL bytes than this share of the sniffed head make a file binary.
/// Terminal logs now and then carry a stray 0x00 and must still import
/// (DESIGN.md 4.17.5); UTF-16 text and executables sit far above it.
const NUL_PERCENT_MAX: usize = 1;

/// Text or not, from the first bytes: an image header or too many NUL bytes refuses.
pub(crate) fn sniff(file: &mut File) -> Result<(), AttachError> {
    let mut head = Vec::with_capacity(SNIFF_BYTES);
    file.by_ref()
        .take(SNIFF_BYTES as u64)
        .read_to_end(&mut head)
        .map_err(|_| AttachError::Unreadable)?;
    if is_image(&head) {
        return Err(AttachError::Image);
    }
    let nuls = head.iter().filter(|b| **b == 0).count();
    if nuls * 100 > head.len() * NUL_PERCENT_MAX {
        return Err(AttachError::Binary);
    }
    Ok(())
}

fn is_image(head: &[u8]) -> bool {
    head.starts_with(b"\x89PNG\r\n\x1a\n")
        || head.starts_with(b"\xff\xd8\xff")
        || head.starts_with(b"GIF87a")
        || head.starts_with(b"GIF89a")
        || head.starts_with(b"BM")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP".as_slice()))
}

/// One line as read: at most `MAX_LINE_BYTES` kept, the rest counted.
pub(crate) struct RawLine {
    pub kept: Vec<u8>,
    pub omitted: usize,
}

impl RawLine {
    /// Lossy text; a cut line says how much was left out.
    pub fn text(&self) -> String {
        // A stray NUL shows as a visible mark, so it never reaches the model or the search.
        let mut text = String::from_utf8_lossy(&self.kept).replace('\0', "\u{2400}");
        if self.omitted > 0 {
            text.push_str(&format!("…（该行已截断，省略 {} 字节）", self.omitted));
        }
        text
    }
}

/// Lines of a reader, one at a time.
pub(crate) struct Lines<R: BufRead> {
    reader: R,
}

impl<R: BufRead> Lines<R> {
    pub fn new(reader: R) -> Self {
        Self { reader }
    }

    /// The next line without its line feed (and a carriage return before it),
    /// or `None` at the end.
    pub fn next_line(&mut self) -> io::Result<Option<RawLine>> {
        let mut line = RawLine {
            kept: Vec::new(),
            omitted: 0,
        };
        let mut any = false;
        loop {
            let buf = self.reader.fill_buf()?;
            if buf.is_empty() {
                return Ok(any.then(|| finish(line)));
            }
            any = true;
            let stop = buf.iter().position(|b| *b == b'\n');
            let piece = &buf[..stop.unwrap_or(buf.len())];
            let room = MAX_LINE_BYTES.saturating_sub(line.kept.len());
            let take = piece.len().min(room);
            line.kept.extend_from_slice(&piece[..take]);
            line.omitted += piece.len() - take;
            let used = stop.map_or(buf.len(), |at| at + 1);
            self.reader.consume(used);
            if stop.is_some() {
                return Ok(Some(finish(line)));
            }
        }
    }
}

fn finish(mut line: RawLine) -> RawLine {
    if line.omitted == 0 && line.kept.last() == Some(&b'\r') {
        line.kept.pop();
    }
    line
}

/// The start of the file for the message: at most `HEAD_LINES` lines and
/// `HEAD_BYTES` bytes. A first line longer than that is cut at a character.
pub(crate) fn head(file: File) -> io::Result<Vec<String>> {
    let mut lines = Lines::new(BufReader::with_capacity(CHUNK, file));
    let mut out: Vec<String> = Vec::new();
    let mut bytes = 0;
    while out.len() < HEAD_LINES {
        let Some(raw) = lines.next_line()? else { break };
        let mut text = raw.text();
        if bytes + text.len() > HEAD_BYTES {
            if out.is_empty() {
                text.truncate(floor_boundary(&text, HEAD_BYTES));
                out.push(text);
            }
            break;
        }
        bytes += text.len();
        out.push(text);
    }
    Ok(out)
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Whether `line` holds `pattern` as a byte string.
pub(crate) fn contains(line: &[u8], pattern: &[u8]) -> bool {
    !pattern.is_empty() && line.windows(pattern.len()).any(|w| w == pattern)
}
