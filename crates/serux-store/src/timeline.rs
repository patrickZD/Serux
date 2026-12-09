//! The timeline of one session: FAE input, AI actions, device output and system events in
//! one list by time (DESIGN.md 3.1.21, F-AUD-02, AC-214, AC-215).
//!
//! It only reads. `step` indexes a bounded number of lines at a time, so a caller can run it
//! on a background thread and a page can be asked for in between; the index holds a time, a
//! source, a connection and a file position per entry, and the text of a row is read again
//! from the file when a page shows it. A line that cannot be read is counted and skipped; a
//! last line without a newline is a crash leftover or a line still being written, and waits.

mod index;
mod render;
mod types;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::StoreError;
use render::Reader;
pub use types::{ActionRow, Filter, Page, Row, Source};
use types::{Entry, FileKind, FileState, What};

/// Frames of one direction closer than this are one row of device output.
pub const GAP_MS: i64 = 500;
/// Most rows one page returns.
pub const PAGE_ROWS: usize = 500;
/// The longest detail text of a row, in characters.
const DETAIL_CHARS: usize = 4000;
/// The longest first line, in characters.
const TEXT_CHARS: usize = 300;

pub struct Timeline {
    dir: PathBuf,
    files: Vec<FileState>,
    /// Connection names; entry `conn` is an index into it. Slot 0 is "no connection".
    conns: Vec<String>,
    entries: Vec<Entry>,
    /// Entry ids by time.
    order: Vec<usize>,
    sorted: bool,
    actions: HashMap<String, usize>,
    unreadable: u64,
    caught_up: bool,
}

impl Timeline {
    /// Look at the session directory. Nothing is read yet: call `step` until it returns 0.
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let mut t = Self {
            dir: dir.to_owned(),
            files: Vec::new(),
            conns: vec![String::new()],
            entries: Vec::new(),
            order: Vec::new(),
            sorted: true,
            actions: HashMap::new(),
            unreadable: 0,
            caught_up: false,
        };
        t.refresh_files()?;
        Ok(t)
    }

    /// Pick up files that appeared since the last look (a connection opened later).
    pub fn refresh_files(&mut self) -> Result<(), StoreError> {
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)?
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n == "events.jsonl" || (n.starts_with("conn-") && n.ends_with(".jsonl")))
            .collect();
        names.sort();
        for name in names {
            let path = self.dir.join(&name);
            if self.files.iter().any(|f| f.path == path) {
                continue;
            }
            let (kind, conn) = match connection_of(&name) {
                Some(id) => (FileKind::Conn, self.intern(&id)),
                None => (FileKind::Events, 0),
            };
            self.files.push(FileState {
                path,
                kind,
                conn,
                offset: 0,
                input: None,
                output: None,
            });
        }
        Ok(())
    }

    /// Index up to `budget` more lines. Returns how many were consumed, 0 when everything
    /// that is complete has been read.
    pub fn step(&mut self, budget: usize) -> usize {
        let mut used = 0;
        for file in 0..self.files.len() {
            if used >= budget {
                break;
            }
            used += self.read_file(file, budget - used);
        }
        if !self.sorted {
            self.sort();
        }
        self.caught_up = used == 0;
        used
    }

    /// Every row without a filter.
    pub fn total(&self) -> usize {
        self.order.len()
    }

    /// The connections that have rows, for the filter's choices.
    pub fn connections(&self) -> Vec<String> {
        self.conns
            .iter()
            .filter(|c| !c.is_empty())
            .cloned()
            .collect()
    }

    pub fn indexing(&self) -> bool {
        !self.caught_up
    }

    /// Rows `offset..offset + limit` of those that pass `filter`, in time order.
    pub fn page(&self, filter: &Filter, offset: usize, limit: usize) -> Page {
        let limit = limit.min(PAGE_ROWS);
        let query = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_lowercase);
        let mut reader = Reader::new(&self.files);
        let (mut matched, mut rows) = (0, Vec::new());
        for &id in &self.order {
            let entry = &self.entries[id];
            if !self.passes(entry, filter) {
                continue;
            }
            let wanted = matched >= offset && rows.len() < limit;
            if wanted || query.is_some() {
                let row = render::row(&self.conns, entry, &mut reader);
                if query.as_deref().is_some_and(|q| !row.matches(q)) {
                    continue;
                }
                if wanted {
                    rows.push(row);
                }
            }
            matched += 1;
        }
        Page {
            rows,
            matched,
            total: self.order.len(),
            indexing: self.indexing(),
            unreadable: self.unreadable,
        }
    }

    fn passes(&self, entry: &Entry, filter: &Filter) -> bool {
        (filter.sources.is_empty() || filter.sources.contains(&entry.source))
            && (filter.connections.is_empty()
                || filter
                    .connections
                    .contains(&self.conns[usize::from(entry.conn)]))
            && Self::in_conversation(entry, filter)
    }

    /// An action of another conversation, or one that names none, is out when a
    /// conversation is asked for (DESIGN.md 3.1.21). Other sources have no conversation.
    fn in_conversation(entry: &Entry, filter: &Filter) -> bool {
        let Some(want) = filter.conversation.as_deref() else {
            return true;
        };
        match &entry.what {
            What::Action(agg) => agg.conversation_id.as_deref() == Some(want),
            _ => true,
        }
    }

    fn intern(&mut self, name: &str) -> u16 {
        if let Some(i) = self.conns.iter().position(|c| c == name) {
            return i as u16;
        }
        self.conns.push(name.to_owned());
        (self.conns.len() - 1) as u16
    }

    fn sort(&mut self) {
        let entries = &self.entries;
        self.order.sort_by_key(|&id| (entries[id].ms, id));
        self.sorted = true;
    }
}

/// `conn-<kind>-<slug>.jsonl` is the log of `<kind>:<slug>`; `None` for any other name.
fn connection_of(name: &str) -> Option<String> {
    let rest = name.strip_prefix("conn-")?.strip_suffix(".jsonl")?;
    let (kind, slug) = rest.split_once('-')?;
    Some(format!("{kind}:{slug}"))
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;
