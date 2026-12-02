//! The conversation list and its text search (DESIGN.md 4.9.13, AC-96).
//!
//! `list` reads only `meta.json` files. `search` also reads `chat.jsonl`, and
//! only the words people typed and the words the assistant answered: not tool
//! results, not thinking, not device output. Both return one page; the cursor
//! is the sort key of the last item, so a page boundary survives new
//! conversations arriving between two calls.

use std::io::{BufRead, BufReader};
use std::path::Path;

use serde::Serialize;
use serux_types::ids::DeviceId;
use time::OffsetDateTime;

use crate::conversation::{
    conversations_root, id_time, is_valid_id, read_meta, CHAT_FILE, META_FILE,
};
use crate::StoreError;

/// Directories read per call, newest ids first.
pub const MAX_SCANNED_DIRS: usize = 1000;
/// Conversations one search looks into.
pub const MAX_SEARCH_CONVERSATIONS: usize = 500;
/// Bytes of `chat.jsonl` one search reads.
pub const MAX_SEARCH_BYTES: u64 = 64 * 1024 * 1024;
/// Lines read between two questions to the caller whether to stop.
pub const STOP_CHECK_LINES: u64 = 1024;
/// Largest page.
pub const MAX_PAGE: usize = 50;
/// Longest query, in characters.
pub const MAX_QUERY_CHARS: usize = 200;
/// A snippet is at most this many characters.
pub const SNIPPET_MAX_CHARS: usize = 120;
/// Characters of context kept on each side of a hit.
const SNIPPET_CONTEXT: usize = 40;
/// A `meta.json` larger than this is not one of ours.
pub(crate) const MAX_META_BYTES: u64 = 1024 * 1024;
/// A `chat.jsonl` line longer than this is skipped, so one huge line cannot
/// take the memory of the whole search.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItem {
    pub id: String,
    pub title: String,
    pub device_ids: Vec<DeviceId>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    pub last_model: Option<String>,
    pub last_endpoint_id: Option<String>,
    pub turns: u64,
    /// `meta.json` is missing, damaged or too new: shown by directory name,
    /// deletable, not resumable. The time fields come from the directory name.
    pub unreadable: bool,
    /// Plain text around the first hit. Only a search has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// One page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub items: Vec<ListItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Not everything was looked at: a search hit its caps, or the list found
    /// more directories than it reads.
    pub partial: bool,
}

/// Which conversations and which page.
#[derive(Debug, Clone, Default)]
pub struct Filter<'a> {
    /// Only conversations that touched this device. Unreadable ones are left out.
    pub device: Option<&'a DeviceId>,
    /// Rows per page, 1 to `MAX_PAGE`.
    pub limit: usize,
    /// From a previous page's `next_cursor`.
    pub cursor: Option<&'a str>,
}

struct Entry {
    item: ListItem,
    /// `updated_at` as Unix nanoseconds; the directory-name time when unreadable.
    key: i128,
}

/// A page of the list, newest `updated_at` first.
pub fn list(home: &Path, filter: &Filter<'_>) -> Result<Listing, StoreError> {
    check_limit(filter.limit)?;
    let (entries, more_dirs) = scan(home, filter)?;
    let mut page: Vec<Entry> = entries.into_iter().take(filter.limit + 1).collect();
    let next_cursor = (page.len() > filter.limit).then(|| cursor_of(&page[filter.limit - 1]));
    page.truncate(filter.limit);
    Ok(Listing {
        items: page.into_iter().map(|e| e.item).collect(),
        next_cursor,
        partial: more_dirs,
    })
}

/// A page of the conversations that hold `query` in their title or in the
/// words of their `chat.jsonl`. Literal and case-insensitive. `should_stop` is
/// asked every `STOP_CHECK_LINES` lines; when it says yes the search ends with
/// `SearchCancelled` and returns nothing, not a part of the answer.
pub fn search(
    home: &Path,
    filter: &Filter<'_>,
    query: &str,
    should_stop: &mut dyn FnMut() -> bool,
) -> Result<Listing, StoreError> {
    check_limit(filter.limit)?;
    let needle = Needle::new(query)?;
    let (entries, _) = scan(home, filter)?;
    let mut run = Run {
        needle,
        bytes: 0,
        lines: 0,
        should_stop,
    };
    let mut hits: Vec<Entry> = Vec::new();
    let (mut examined, mut partial, mut more) = (0, false, false);
    for entry in entries.into_iter().filter(|e| !e.item.unreadable) {
        if hits.len() == filter.limit {
            more = true;
            break;
        }
        if examined >= MAX_SEARCH_CONVERSATIONS || run.bytes >= MAX_SEARCH_BYTES {
            partial = true;
            break;
        }
        examined += 1;
        match run.examine(home, entry)? {
            Found::Hit(hit) => hits.push(*hit),
            Found::Miss => {}
            Found::OutOfBudget => {
                partial = true;
                break;
            }
        }
    }
    let next_cursor = (more && !hits.is_empty()).then(|| cursor_of(&hits[hits.len() - 1]));
    Ok(Listing {
        items: hits.into_iter().map(|e| e.item).collect(),
        next_cursor,
        partial,
    })
}

fn check_limit(limit: usize) -> Result<(), StoreError> {
    if (1..=MAX_PAGE).contains(&limit) {
        Ok(())
    } else {
        Err(StoreError::InvalidInput("limit".to_owned()))
    }
}

fn cursor_of(entry: &Entry) -> String {
    format!("{}:{}", entry.key, entry.item.id)
}

/// `<nanos>:<id>` back into the sort key of the last row of the previous page.
fn parse_cursor(cursor: &str) -> Result<(i128, String), StoreError> {
    let bad = || StoreError::InvalidInput("cursor".to_owned());
    let (nanos, id) = cursor.split_once(':').ok_or_else(bad)?;
    if !is_valid_id(id) {
        return Err(bad());
    }
    Ok((nanos.parse::<i128>().map_err(|_| bad())?, id.to_owned()))
}

/// The rows that pass the filter and lie after the cursor, newest first, and
/// whether there were more directories than `MAX_SCANNED_DIRS`.
fn scan(home: &Path, filter: &Filter<'_>) -> Result<(Vec<Entry>, bool), StoreError> {
    let after = filter.cursor.map(parse_cursor).transpose()?;
    let (ids, more) = recent_ids(home)?;
    let mut entries: Vec<Entry> = ids
        .iter()
        .filter_map(|id| load_entry(home, id))
        .filter(|e| passes(e, filter.device, after.as_ref()))
        .collect();
    entries.sort_by(|a, b| (b.key, &b.item.id).cmp(&(a.key, &a.item.id)));
    Ok((entries, more))
}

/// Names of the newest conversation directories (see `conversation::all_ids`).
fn recent_ids(home: &Path) -> Result<(Vec<String>, bool), StoreError> {
    let mut ids = crate::conversation::all_ids(home)?;
    ids.sort_unstable_by(|a, b| b.cmp(a));
    let more = ids.len() > MAX_SCANNED_DIRS;
    ids.truncate(MAX_SCANNED_DIRS);
    Ok((ids, more))
}

/// The row of one directory. `None` for a readable conversation with no turn.
fn load_entry(home: &Path, id: &str) -> Option<Entry> {
    let dir = conversations_root(home).join(id);
    let small = std::fs::metadata(dir.join(META_FILE)).is_ok_and(|m| m.len() <= MAX_META_BYTES);
    match small.then(|| read_meta(&dir).ok()).flatten() {
        Some(meta) if meta.turns == 0 => None,
        Some(meta) => Some(Entry {
            key: meta.updated_at.unix_timestamp_nanos(),
            item: ListItem {
                id: meta.id,
                title: meta.title,
                device_ids: meta.device_ids,
                created_at: meta.created_at,
                updated_at: meta.updated_at,
                last_model: meta.last_model,
                last_endpoint_id: meta.last_endpoint_id,
                turns: meta.turns,
                unreadable: false,
                snippet: None,
            },
        }),
        None => Some(unreadable_entry(id)),
    }
}

fn unreadable_entry(id: &str) -> Entry {
    let at = id_time(id).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    Entry {
        key: at.unix_timestamp_nanos(),
        item: ListItem {
            id: id.to_owned(),
            title: String::new(),
            device_ids: Vec::new(),
            created_at: at,
            updated_at: at,
            last_model: None,
            last_endpoint_id: None,
            turns: 0,
            unreadable: true,
            snippet: None,
        },
    }
}

fn passes(entry: &Entry, device: Option<&DeviceId>, after: Option<&(i128, String)>) -> bool {
    let device_ok = device.is_none_or(|d| entry.item.device_ids.contains(d));
    let cursor_ok = after.is_none_or(|(key, id)| (entry.key, &entry.item.id) < (*key, id));
    device_ok && cursor_ok
}

/// The query, lowercased once.
struct Needle(Vec<char>);

impl Needle {
    fn new(query: &str) -> Result<Self, StoreError> {
        let query = query.trim();
        let count = query.chars().count();
        if count == 0 || count > MAX_QUERY_CHARS {
            return Err(StoreError::InvalidInput("query".to_owned()));
        }
        Ok(Self(query.chars().flat_map(char::to_lowercase).collect()))
    }

    /// Plain text around the first hit in `text`, if there is one. Case is
    /// folded per character, and each folded character remembers the original
    /// one it came from, so the snippet is cut from the original text.
    fn snippet_in(&self, text: &str) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut folded: Vec<char> = Vec::with_capacity(chars.len());
        let mut origin: Vec<usize> = Vec::with_capacity(chars.len());
        for (i, c) in chars.iter().enumerate() {
            for lower in c.to_lowercase() {
                folded.push(lower);
                origin.push(i);
            }
        }
        let at = folded.windows(self.0.len()).position(|w| w == self.0)?;
        let first = origin[at];
        let last = origin[at + self.0.len() - 1];
        let from = first.saturating_sub(SNIPPET_CONTEXT);
        let to = (last + 1 + SNIPPET_CONTEXT).min(chars.len());
        Some(plain(&chars[from..to]))
    }
}

/// Whitespace and control characters become single spaces; at most
/// `SNIPPET_MAX_CHARS` characters stay.
fn plain(chars: &[char]) -> String {
    let mut out = String::new();
    let mut gap = true;
    for &c in chars {
        if c.is_whitespace() || c.is_control() {
            if !gap {
                out.push(' ');
            }
            gap = true;
        } else {
            out.push(c);
            gap = false;
        }
    }
    out.trim_end().chars().take(SNIPPET_MAX_CHARS).collect()
}

enum Found {
    Hit(Box<Entry>),
    Miss,
    OutOfBudget,
}

/// What one search has used so far.
struct Run<'a> {
    needle: Needle,
    bytes: u64,
    lines: u64,
    should_stop: &'a mut dyn FnMut() -> bool,
}

impl Run<'_> {
    fn examine(&mut self, home: &Path, mut entry: Entry) -> Result<Found, StoreError> {
        if (self.should_stop)() {
            return Err(StoreError::SearchCancelled);
        }
        if let Some(snippet) = self.needle.snippet_in(&entry.item.title) {
            entry.item.snippet = Some(snippet);
            return Ok(Found::Hit(Box::new(entry)));
        }
        let path = conversations_root(home)
            .join(&entry.item.id)
            .join(CHAT_FILE);
        Ok(match self.scan_chat(&path)? {
            Scanned::Hit(snippet) => {
                entry.item.snippet = Some(snippet);
                Found::Hit(Box::new(entry))
            }
            Scanned::Miss => Found::Miss,
            Scanned::OutOfBudget => Found::OutOfBudget,
        })
    }

    /// A file that cannot be read has no hits; it does not fail the search.
    fn scan_chat(&mut self, path: &Path) -> Result<Scanned, StoreError> {
        let Ok(file) = std::fs::File::open(path) else {
            return Ok(Scanned::Miss);
        };
        let mut reader = BufReader::new(file);
        let mut buf = Vec::new();
        while let Ok(Some((read, too_long))) =
            read_capped_line(&mut reader, &mut buf, MAX_LINE_BYTES)
        {
            self.bytes += read;
            self.lines += 1;
            if self.lines.is_multiple_of(STOP_CHECK_LINES) && (self.should_stop)() {
                return Err(StoreError::SearchCancelled);
            }
            if self.bytes > MAX_SEARCH_BYTES {
                return Ok(Scanned::OutOfBudget);
            }
            if let (false, Some(s)) = (too_long, self.hit_in_line(&buf)) {
                return Ok(Scanned::Hit(s));
            }
        }
        Ok(Scanned::Miss)
    }

    fn hit_in_line(&self, line: &[u8]) -> Option<String> {
        let value: serde_json::Value = serde_json::from_slice(line).ok()?;
        words(&value)
            .into_iter()
            .find_map(|text| self.needle.snippet_in(text))
    }
}

enum Scanned {
    Hit(String),
    Miss,
    OutOfBudget,
}

/// Read one line into `buf` (without its newline), keeping at most `cap` bytes.
/// Returns the bytes consumed and whether the line was longer than `cap` (then
/// `buf` holds nothing useful), or `None` at the end of the file.
fn read_capped_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<Option<(u64, bool)>> {
    buf.clear();
    let (mut consumed, mut too_long) = (0_u64, false);
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            return Ok((consumed > 0).then_some((consumed, too_long)));
        }
        let newline = chunk.iter().position(|&b| b == b'\n');
        let take = newline.map_or(chunk.len(), |i| i + 1);
        if buf.len() + take <= cap {
            buf.extend_from_slice(&chunk[..take]);
        } else {
            too_long = true;
        }
        reader.consume(take);
        consumed += take as u64;
        if newline.is_some() {
            return Ok(Some((consumed, too_long)));
        }
    }
}

/// The words of a `chat.jsonl` line that a search looks into: what the person
/// typed (`out`) and what the assistant said (`in`). Tool results, notes and
/// everything else are not searched. A line of another format version is skipped.
fn words(line: &serde_json::Value) -> Vec<&str> {
    if line["v"] != 1 {
        return Vec::new();
    }
    let body = &line["body"];
    match line["kind"].as_str() {
        Some("out") => body["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["role"] == "user")
            .flat_map(|m| text_blocks(&m["content"]))
            .map(person_text)
            .collect(),
        Some("in") => text_blocks(&body["content"]).collect(),
        _ => Vec::new(),
    }
}

fn text_blocks(content: &serde_json::Value) -> impl Iterator<Item = &str> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
}

/// What the person typed, out of a message as sent: without the leading
/// `<serux_context>` block and the reference cards after the words. The same
/// rule as `serux_agent::prompt::person_text`, which this crate cannot call
/// (DESIGN.md 4.2); the test below pins the two block markers.
fn person_text(message: &str) -> &str {
    const END: &str = "</serux_context>";
    let mut text = message;
    if text.starts_with("<serux_context>") {
        if let Some(i) = text.find(END) {
            text = text[i + END.len()..].trim_start_matches('\n');
        }
    }
    let first_card = [
        "\n\n<device_output ",
        "\n\n<local_output ",
        "\n\n<attached_file ",
    ]
    .iter()
    .filter_map(|tag| text.find(tag))
    .min();
    match first_card {
        Some(i) => &text[..i],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ChatTurn, ChatWriter};
    use crate::conversation::{create_with, read_meta, write_meta};
    use crate::testutil::TempDir;
    use serde_json::json;
    use std::path::PathBuf;
    use time::macros::datetime;

    const BASE: OffsetDateTime = datetime!(2026-11-01 10:00:00 UTC);

    fn dev(s: &str) -> DeviceId {
        DeviceId::new(s).unwrap()
    }

    /// A conversation created `created_days` after BASE and last used
    /// `updated_days` after BASE, with `turns` turns.
    fn make(
        home: &Path,
        suffix: u16,
        created_days: i64,
        updated_days: i64,
        title: &str,
    ) -> PathBuf {
        let created = BASE + time::Duration::days(created_days);
        let dir = create_with(home, created, &mut || suffix).unwrap();
        let mut meta = read_meta(&dir.path).unwrap();
        meta.title = title.to_owned();
        meta.turns = 1;
        meta.updated_at = BASE + time::Duration::days(updated_days);
        write_meta(&dir.path, &meta).unwrap();
        dir.path
    }

    fn set_devices(dir: &Path, devices: &[&str]) {
        let mut meta = read_meta(dir).unwrap();
        meta.device_ids = devices.iter().map(|d| dev(d)).collect();
        write_meta(dir, &meta).unwrap();
    }

    fn turn() -> ChatTurn<'static> {
        ChatTurn {
            ts: BASE,
            turn: 1,
            endpoint: "ep",
            model: "m",
        }
    }

    fn say(dir: &Path, user: &str, assistant: &str) {
        let mut w = ChatWriter::open(&dir.join(CHAT_FILE)).unwrap();
        let out =
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": user}]}]});
        w.append_out(&turn(), "p1", &out, &[]).unwrap();
        let reply = json!({"content": [{"type": "text", "text": assistant}]});
        w.append_in(&turn(), &reply, None, &[]).unwrap();
    }

    fn tool_result(dir: &Path, content: &str) {
        let mut w = ChatWriter::open(&dir.join(CHAT_FILE)).unwrap();
        let body = json!({"call_id": "c1", "content": content, "is_error": false});
        w.append_tool(&turn(), &body, &[]).unwrap();
    }

    fn page(limit: usize) -> Filter<'static> {
        Filter {
            device: None,
            limit,
            cursor: None,
        }
    }

    fn ids(listing: &Listing) -> Vec<&str> {
        listing.items.iter().map(|i| i.id.as_str()).collect()
    }

    fn find(home: &Path, query: &str) -> Listing {
        search(home, &page(50), query, &mut || false).unwrap()
    }

    #[test]
    fn conversation_search_does_not_look_into_feedback_lines() {
        let line = json!({
            "v": 1, "kind": "feedback",
            "body": {"answer_seq": 1, "state": "helpful", "note": "find me", "tags": []},
        });
        assert!(words(&line).is_empty());
    }

    #[test]
    fn conversation_search_skips_the_note_of_a_mode_switch() {
        // An older reader knows `note` lines only as lines to skip (T141).
        let note = json!({
            "v": 1, "kind": "note",
            "body": {"what": "mode_changed", "from": "ask", "to": "observe", "scope": "session"},
        });
        assert!(words(&note).is_empty());
    }

    #[test]
    fn conversation_list_sorts_by_updated_at_not_by_creation() {
        let home = TempDir::new();
        let old_but_used = make(home.path(), 1, 0, 9, "used lately");
        make(home.path(), 2, 5, 5, "newer, idle");

        let listing = list(home.path(), &page(10)).unwrap();

        let first = old_but_used.file_name().unwrap().to_str().unwrap();
        assert_eq!(listing.items[0].id, first);
        assert_eq!(listing.items.len(), 2);
        assert!(!listing.partial && listing.next_cursor.is_none());
    }

    #[test]
    fn conversation_list_leaves_out_a_conversation_with_no_turn() {
        let home = TempDir::new();
        create_with(home.path(), BASE, &mut || 1).unwrap();
        make(home.path(), 2, 1, 1, "real");

        let listing = list(home.path(), &page(10)).unwrap();

        assert_eq!(listing.items.len(), 1);
        assert_eq!(listing.items[0].title, "real");
    }

    #[test]
    fn conversation_list_pages_with_a_cursor_without_gaps_or_repeats() {
        let home = TempDir::new();
        for n in 0..5_u16 {
            make(home.path(), n, i64::from(n), i64::from(n), "t");
        }
        let mut seen = Vec::new();
        let mut cursor: Option<String> = None;

        loop {
            let filter = Filter {
                device: None,
                limit: 2,
                cursor: cursor.as_deref(),
            };
            let listing = list(home.path(), &filter).unwrap();
            seen.extend(listing.items.iter().map(|i| i.id.clone()));
            cursor = listing.next_cursor;
            if cursor.is_none() {
                break;
            }
        }

        let mut sorted = seen.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(seen.len(), 5);
        assert_eq!(seen, sorted);
    }

    #[test]
    fn conversation_list_filters_by_device_and_drops_unreadable_ones_then() {
        let home = TempDir::new();
        let a = make(home.path(), 1, 1, 1, "on a");
        let b = make(home.path(), 2, 2, 2, "on b");
        set_devices(&a, &["thor-a"]);
        set_devices(&b, &["thor-b", "thor-a"]);
        let broken = make(home.path(), 3, 3, 3, "x");
        std::fs::write(broken.join(META_FILE), "{ not json").unwrap();
        let only_a = dev("thor-a");

        let filtered = Filter {
            device: Some(&only_a),
            limit: 10,
            cursor: None,
        };
        let some = list(home.path(), &filtered).unwrap();
        let all = list(home.path(), &page(10)).unwrap();

        assert_eq!(some.items.len(), 2);
        assert!(some.items.iter().all(|i| !i.unreadable));
        assert_eq!(all.items.len(), 3);
    }

    #[test]
    fn conversation_list_shows_a_damaged_missing_or_too_new_meta_as_unreadable() {
        let home = TempDir::new();
        let ok = make(home.path(), 1, 1, 1, "fine");
        let damaged = make(home.path(), 2, 2, 2, "x");
        let missing = make(home.path(), 3, 3, 3, "x");
        let newer = make(home.path(), 4, 4, 4, "x");
        std::fs::write(damaged.join(META_FILE), "{ not json").unwrap();
        std::fs::remove_file(missing.join(META_FILE)).unwrap();
        let text = std::fs::read_to_string(newer.join(META_FILE)).unwrap();
        std::fs::write(
            newer.join(META_FILE),
            text.replace("\"schema_version\": 1", "\"schema_version\": 99"),
        )
        .unwrap();

        let listing = list(home.path(), &page(10)).unwrap();

        assert_eq!(listing.items.len(), 4);
        let flags: Vec<(&str, bool)> = listing
            .items
            .iter()
            .map(|i| (i.id.as_str(), i.unreadable))
            .collect();
        let name = |p: &PathBuf| p.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(flags.contains(&(name(&ok).as_str(), false)));
        for broken in [&damaged, &missing, &newer] {
            assert!(flags.contains(&(name(broken).as_str(), true)));
        }
        // The too-new file is not rewritten.
        assert!(std::fs::read_to_string(newer.join(META_FILE))
            .unwrap()
            .contains("99"));
    }

    #[test]
    fn conversation_list_ignores_names_that_are_not_ids_and_stray_files() {
        let home = TempDir::new();
        make(home.path(), 1, 1, 1, "real");
        let root = conversations_root(home.path());
        std::fs::create_dir_all(root.join("notes")).unwrap();
        std::fs::write(root.join("20261101-100000-abcd"), "a file, not a directory").unwrap();

        let listing = list(home.path(), &page(10)).unwrap();

        assert_eq!(listing.items.len(), 1);
    }

    #[test]
    fn conversation_list_reads_at_most_a_thousand_directories_and_says_so() {
        let home = TempDir::new();
        let root = conversations_root(home.path());
        for n in 0..=MAX_SCANNED_DIRS {
            std::fs::create_dir_all(root.join(format!("20260101-0000{:02}-{n:04x}", n % 60)))
                .unwrap();
        }

        let listing = list(home.path(), &page(50)).unwrap();

        assert!(listing.partial);
    }

    #[test]
    fn conversation_list_refuses_a_bad_limit_and_a_bad_cursor() {
        let home = TempDir::new();
        let bad_cursor = Filter {
            cursor: Some("../../x"),
            ..page(10)
        };

        assert!(list(home.path(), &page(0)).is_err());
        assert!(list(home.path(), &page(MAX_PAGE + 1)).is_err());
        assert!(list(home.path(), &bad_cursor).is_err());
    }

    #[test]
    fn conversation_list_of_a_home_with_no_conversations_is_empty() {
        let home = TempDir::new();

        let listing = list(home.path(), &page(10)).unwrap();

        assert!(listing.items.is_empty() && !listing.partial);
    }

    #[test]
    fn conversation_search_finds_words_of_both_sides_in_any_case_and_in_chinese() {
        let home = TempDir::new();
        let c = make(home.path(), 1, 1, 1, "first");
        say(&c, "Why does U-Boot hang?", "Check the DDR 初始化 step");

        assert_eq!(find(home.path(), "u-boot").items.len(), 1);
        assert_eq!(find(home.path(), "ddr").items.len(), 1);
        assert_eq!(find(home.path(), "初始化").items.len(), 1);
        assert!(find(home.path(), "absent word").items.is_empty());
    }

    #[test]
    fn conversation_search_finds_the_title_and_lists_a_conversation_once() {
        let home = TempDir::new();
        let c = make(home.path(), 1, 1, 1, "Boot loop on Thor");
        say(&c, "boot loop again", "ok");

        let hit = find(home.path(), "boot loop");

        assert_eq!(hit.items.len(), 1);
        assert!(hit.items[0]
            .snippet
            .as_deref()
            .unwrap()
            .contains("Boot loop"));
    }

    #[test]
    fn conversation_search_does_not_look_into_tool_results_or_the_context_block() {
        let home = TempDir::new();
        let c = make(home.path(), 1, 1, 1, "t");
        let user = "<serux_context>\nplatform: pegasus\n</serux_context>\n\nhello there\n\n<device_output a>\nsecretwordone\n</device_output>";
        say(&c, user, "fine");
        tool_result(&c, "secretwordtwo from a tool");

        assert!(find(home.path(), "secretwordtwo").items.is_empty());
        assert!(find(home.path(), "pegasus").items.is_empty());
        assert!(find(home.path(), "secretwordone").items.is_empty());
        assert_eq!(find(home.path(), "hello there").items.len(), 1);
    }

    #[test]
    fn conversation_search_snippet_is_plain_short_text_around_the_hit() {
        let home = TempDir::new();
        let c = make(home.path(), 1, 1, 1, "t");
        let long = format!("{}needle{}", "a\n  b ".repeat(60), "\tc d".repeat(60));
        say(&c, &long, "x");

        let snippet = find(home.path(), "NEEDLE").items[0]
            .snippet
            .clone()
            .unwrap();

        assert!(snippet.contains("needle"));
        assert!(snippet.chars().count() <= SNIPPET_MAX_CHARS);
        assert!(!snippet.contains(['\n', '\t', '{', '"']));
        assert!(!snippet.contains("  "));
    }

    #[test]
    fn conversation_search_asks_to_stop_every_thousand_lines_and_then_returns_nothing() {
        let home = TempDir::new();
        let long = make(home.path(), 1, 1, 1, "t");
        for _ in 0..(STOP_CHECK_LINES as usize + 10) {
            say(&long, "filler", "filler");
        }
        let mut asked = 0;

        // The first question is before the conversation; the second can only
        // come from the line counter.
        let result = search(home.path(), &page(10), "absent", &mut || {
            asked += 1;
            asked > 1
        });

        assert!(matches!(result, Err(StoreError::SearchCancelled)));
    }

    #[test]
    fn conversation_search_cancelled_between_conversations_keeps_the_hits_to_itself() {
        let home = TempDir::new();
        let hit = make(home.path(), 1, 2, 2, "t");
        say(&hit, "findme", "x");
        let other = make(home.path(), 2, 1, 1, "t");
        say(&other, "findme too", "x");
        let mut asked = 0;

        let result = search(home.path(), &page(10), "findme", &mut || {
            asked += 1;
            asked > 1
        });

        assert!(matches!(result, Err(StoreError::SearchCancelled)));
    }

    #[test]
    fn conversation_search_stops_at_the_conversation_cap_and_says_partial() {
        let home = TempDir::new();
        for n in 0..=MAX_SEARCH_CONVERSATIONS as u16 {
            make(home.path(), n, 0, i64::from(n), "t");
        }

        let result = find(home.path(), "nothing matches this");

        assert!(result.partial);
        assert!(result.items.is_empty());
    }

    #[test]
    fn conversation_search_stops_at_the_byte_cap_and_says_partial() {
        let home = TempDir::new();
        let big = make(home.path(), 1, 1, 1, "t");
        let junk = format!("{}\n", "x".repeat(1024 * 1024));
        let mut file = std::fs::File::create(big.join(CHAT_FILE)).unwrap();
        for _ in 0..70 {
            std::io::Write::write_all(&mut file, junk.as_bytes()).unwrap();
        }
        make(home.path(), 2, 0, 0, "older");

        let result = find(home.path(), "needle");

        assert!(result.partial && result.items.is_empty());
    }

    #[test]
    fn conversation_search_skips_a_line_longer_than_the_line_cap_and_goes_on() {
        let home = TempDir::new();
        let c = make(home.path(), 1, 1, 1, "t");
        let huge = format!("{{\"junk\":\"{}\"}}\n", "z".repeat(MAX_LINE_BYTES + 10));
        std::fs::write(c.join(CHAT_FILE), huge).unwrap();
        say(&c, "after the huge line", "x");

        assert_eq!(find(home.path(), "after the huge").items.len(), 1);
    }

    #[test]
    fn conversation_search_pages_through_its_hits() {
        let home = TempDir::new();
        for n in 0..3_u16 {
            let c = make(home.path(), n, i64::from(n), i64::from(n), "t");
            say(&c, "common word", "x");
        }
        let first = search(home.path(), &page(2), "common", &mut || false).unwrap();
        let rest = Filter {
            cursor: first.next_cursor.as_deref(),
            ..page(2)
        };

        let second = search(home.path(), &rest, "common", &mut || false).unwrap();

        assert_eq!((first.items.len(), second.items.len()), (2, 1));
        assert!(second.next_cursor.is_none());
        assert!(!ids(&first).contains(&ids(&second)[0]));
    }

    #[test]
    fn conversation_search_respects_the_device_filter_and_ignores_unreadable_ones() {
        let home = TempDir::new();
        let a = make(home.path(), 1, 1, 1, "t");
        let b = make(home.path(), 2, 2, 2, "t");
        say(&a, "shared words", "x");
        say(&b, "shared words", "x");
        set_devices(&a, &["thor-a"]);
        std::fs::write(b.join(META_FILE), "{ broken").unwrap();
        let only_a = dev("thor-a");
        let filter = Filter {
            device: Some(&only_a),
            ..page(10)
        };

        let some = search(home.path(), &filter, "shared", &mut || false).unwrap();
        let all = find(home.path(), "shared");

        assert_eq!(some.items.len(), 1);
        assert_eq!(
            all.items.len(),
            1,
            "an unreadable conversation is not searched"
        );
    }

    #[test]
    fn conversation_search_refuses_an_empty_or_too_long_query() {
        let home = TempDir::new();

        for q in ["", "   ", &"x".repeat(MAX_QUERY_CHARS + 1)] {
            assert!(search(home.path(), &page(10), q, &mut || false).is_err());
        }
        assert!(search(
            home.path(),
            &page(10),
            &"x".repeat(MAX_QUERY_CHARS),
            &mut || false
        )
        .is_ok());
    }
}
