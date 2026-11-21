//! Customer tag library in `<SERUX_HOME>/tags.json` (F-DEV-06, ADR-0041, AC-54).
//!
//! A tag has a name and a colour from a fixed palette of six. The colour is
//! only a look: it never stands for risk or state. A device stores tag ids, and
//! a session's `meta.json` stores the name it had at that time, so renaming a
//! tag later does not rewrite history.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{TagId, SLUG_MAX_LEN};
use time::OffsetDateTime;

use crate::device::{clean_terms, slugify, DeviceBook};
use crate::json_file::{read_json, write_json};
use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const TAGS_FILE: &str = "tags.json";
/// Format version written today.
pub const TAGS_SCHEMA: u32 = 1;
/// Longest accepted tag name, in characters.
pub const TAG_NAME_MAX_CHARS: usize = 40;

/// The six colours of ADR-0041, in the order new tags receive them. The names
/// match the `--srx-tag-*` variables in `tokens.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagColor {
    Violet,
    Pink,
    Teal,
    Indigo,
    Sand,
    Steel,
}

impl TagColor {
    pub const PALETTE: [TagColor; 6] = [
        TagColor::Violet,
        TagColor::Pink,
        TagColor::Teal,
        TagColor::Indigo,
        TagColor::Sand,
        TagColor::Steel,
    ];
}

/// v0.1 has one kind. Others (platform, project) come with later versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagKind {
    Customer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: TagId,
    pub name: String,
    pub kind: TagKind,
    pub color: TagColor,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Words that must not leave this computer for any device with this tag (F-DEV-07).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_terms: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct TagsFile {
    schema_version: u32,
    #[serde(default)]
    tags: Vec<Tag>,
}

/// What the picker needs for one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagChoice {
    pub tag: Tag,
    pub devices_using: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagBook {
    tags: Vec<Tag>,
}

impl TagBook {
    pub fn load(home: &Path) -> Result<Self, StoreError> {
        let file: Option<TagsFile> = read_json(&home.join(TAGS_FILE), TAGS_FILE, TAGS_SCHEMA)?;
        let tags = file.map(|f| f.tags).unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        for t in &tags {
            if !seen.insert(t.id.as_str()) {
                return Err(StoreError::InvalidDocument {
                    file: TAGS_FILE.to_owned(),
                    why: format!("tag id {:?} appears more than once", t.id.as_str()),
                });
            }
        }
        Ok(Self { tags })
    }

    pub fn save(&self, home: &Path) -> Result<(), StoreError> {
        let file = TagsFile {
            schema_version: TAGS_SCHEMA,
            tags: self.tags.clone(),
        };
        write_json(&home.join(TAGS_FILE), &file)
    }

    pub fn list(&self) -> &[Tag] {
        &self.tags
    }

    pub fn get(&self, id: &TagId) -> Option<&Tag> {
        self.tags.iter().find(|t| &t.id == id)
    }

    /// The first palette colour no tag uses. When all six are in use, start over.
    fn next_color(&self) -> TagColor {
        TagColor::PALETTE
            .iter()
            .copied()
            .find(|c| !self.tags.iter().any(|t| t.color == *c))
            .unwrap_or(TagColor::PALETTE[self.tags.len() % TagColor::PALETTE.len()])
    }

    fn name_taken(&self, name: &str, except: Option<&TagId>) -> bool {
        let wanted = name.to_lowercase();
        self.tags
            .iter()
            .any(|t| Some(&t.id) != except && t.name.to_lowercase() == wanted)
    }

    /// Add a tag. The colour is the next one in the palette unless given. The
    /// id comes from the name and gets a numeric suffix on a clash. A name that
    /// matches an existing tag, ignoring case, is refused.
    pub fn create(
        &mut self,
        name: &str,
        color: Option<TagColor>,
        now: OffsetDateTime,
    ) -> Result<&Tag, StoreError> {
        let name = checked_name(name)?;
        if self.name_taken(&name, None) {
            return Err(StoreError::InvalidInput(format!(
                "a tag named {name:?} already exists"
            )));
        }
        let id = unique_id(&name, |s| self.tags.iter().any(|t| t.id.as_str() == s))?;
        let color = color.unwrap_or_else(|| self.next_color());
        self.tags.push(Tag {
            id,
            name,
            kind: TagKind::Customer,
            color,
            created_at: now,
            custom_terms: Vec::new(),
        });
        self.tags
            .last()
            .ok_or_else(|| StoreError::NotFound("the tag that was just added".into()))
    }

    pub fn rename(&mut self, id: &TagId, name: &str) -> Result<&Tag, StoreError> {
        let name = checked_name(name)?;
        if self.name_taken(&name, Some(id)) {
            return Err(StoreError::InvalidInput(format!(
                "a tag named {name:?} already exists"
            )));
        }
        let tag = self.find_mut(id)?;
        tag.name = name;
        Ok(tag)
    }

    pub fn set_color(&mut self, id: &TagId, color: TagColor) -> Result<&Tag, StoreError> {
        let tag = self.find_mut(id)?;
        tag.color = color;
        Ok(tag)
    }

    /// Replace the tag's custom words. Bad words are refused and the tag stays as it was.
    pub fn set_custom_terms(&mut self, id: &TagId, terms: Vec<String>) -> Result<&Tag, StoreError> {
        let terms = clean_terms(terms)?;
        let tag = self.find_mut(id)?;
        tag.custom_terms = terms;
        Ok(tag)
    }

    fn find_mut(&mut self, id: &TagId) -> Result<&mut Tag, StoreError> {
        self.tags
            .iter_mut()
            .find(|t| &t.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("tag {id}")))
    }

    /// Remove a tag from the library. The caller has already asked the user if
    /// devices still use it, and removes it from them with
    /// `DeviceBook::remove_tag_everywhere`. Past sessions keep their snapshot.
    pub fn delete(&mut self, id: &TagId) -> Result<Tag, StoreError> {
        let at = self
            .tags
            .iter()
            .position(|t| &t.id == id)
            .ok_or_else(|| StoreError::NotFound(format!("tag {id}")))?;
        Ok(self.tags.remove(at))
    }

    /// Tags matching `query` (a case-insensitive substring of the name; empty
    /// matches all), ordered for the picker: most recently used first.
    /// "Recently used" is read from the device list, newest device first, so no
    /// extra field is stored. Tags no device uses come last, newest first.
    pub fn search(&self, query: &str, devices: &DeviceBook) -> Vec<TagChoice> {
        let needle = query.trim().to_lowercase();
        // Rank = position of the newest device that carries the tag, so the tag
        // used on the most recently created device comes first.
        let rank = |tag: &Tag| {
            devices
                .list()
                .iter()
                .rposition(|d| d.tags.contains(&tag.id))
        };
        let mut found: Vec<&Tag> = self
            .tags
            .iter()
            .filter(|t| t.name.to_lowercase().contains(&needle))
            .collect();
        // Unused tags have no rank. Among them, and among ties, newer tags first.
        found.sort_by(|a, b| {
            rank(b)
                .cmp(&rank(a))
                .then_with(|| b.created_at.cmp(&a.created_at))
        });
        found
            .into_iter()
            .map(|t| TagChoice {
                tag: t.clone(),
                devices_using: devices.tag_use_count(&t.id),
            })
            .collect()
    }

    /// True when the picker should offer "create": the query is not empty and
    /// no tag has exactly that name, ignoring case.
    pub fn offers_create(&self, query: &str) -> bool {
        let query = query.trim();
        !query.is_empty() && !self.name_taken(query, None)
    }

    /// How many devices would lose `id` if it were deleted. The UI asks the
    /// user first when this is above zero (AC-54).
    pub fn impact_of_delete(&self, id: &TagId, devices: &DeviceBook) -> usize {
        devices.tag_use_count(id)
    }
}

fn checked_name(name: &str) -> Result<String, StoreError> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(StoreError::InvalidInput("tag name is required".into()));
    }
    if name.chars().count() > TAG_NAME_MAX_CHARS {
        return Err(StoreError::InvalidInput(format!(
            "tag name is longer than {TAG_NAME_MAX_CHARS} characters"
        )));
    }
    Ok(name)
}

/// An id from the name, with `-2`, `-3`, ... added until `taken` says no. The
/// suffix counts inside the slug length limit.
fn unique_id(name: &str, taken: impl Fn(&str) -> bool) -> Result<TagId, StoreError> {
    let base = slugify(name);
    let mut candidate = base.clone();
    let mut n: u32 = 2;
    while taken(&candidate) {
        let suffix = format!("-{n}");
        let keep = SLUG_MAX_LEN - suffix.len();
        let stem = base
            .get(..keep.min(base.len()))
            .unwrap_or(&base)
            .trim_end_matches('-');
        candidate = format!("{stem}{suffix}");
        n += 1;
    }
    TagId::new(&candidate).map_err(|e| StoreError::InvalidInput(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceInput;
    use crate::testutil::TempDir;
    use time::macros::datetime;

    fn t(day: u8) -> OffsetDateTime {
        datetime!(2026-11-01 08:00:00 UTC) + time::Duration::days(i64::from(day))
    }

    fn book_with(names: &[&str]) -> TagBook {
        let mut book = TagBook::default();
        for (i, n) in names.iter().enumerate() {
            book.create(n, None, t(i as u8)).unwrap();
        }
        book
    }

    fn id(s: &str) -> TagId {
        TagId::new(s).unwrap()
    }

    fn device_with(book: &mut DeviceBook, name: &str, tags: &[&str]) {
        book.create(DeviceInput {
            name: name.into(),
            tags: tags.iter().map(|s| id(s)).collect(),
            ..DeviceInput::default()
        })
        .unwrap();
    }

    #[test]
    fn a_v01_tags_file_reads_with_no_custom_terms() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(TAGS_FILE),
            r#"{"schema_version":1,"tags":[{"id":"acme","name":"Acme","kind":"customer","color":"sand","created_at":"2026-11-01T00:00:00Z"}]}"#,
        )
        .unwrap();

        let book = TagBook::load(dir.path()).unwrap();

        assert!(book.list()[0].custom_terms.is_empty());
    }

    #[test]
    fn custom_terms_round_trip_and_are_left_out_when_empty() {
        let dir = TempDir::new();
        let mut book = book_with(&["Acme", "Beta"]);
        book.set_custom_terms(&id("acme"), vec![" falcon ".into(), "falcon".into()])
            .unwrap();
        book.save(dir.path()).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(TAGS_FILE)).unwrap())
                .unwrap();

        assert_eq!(
            json["tags"][0]["custom_terms"],
            serde_json::json!(["falcon"])
        );
        assert!(json["tags"][1].get("custom_terms").is_none());
        assert_eq!(TagBook::load(dir.path()).unwrap(), book);
    }

    #[test]
    fn bad_custom_terms_leave_the_tag_unchanged() {
        let mut book = book_with(&["Acme"]);
        book.set_custom_terms(&id("acme"), vec!["falcon".into()])
            .unwrap();

        let r = book.set_custom_terms(&id("acme"), vec!["x".repeat(500)]);

        assert!(matches!(r, Err(StoreError::InvalidInput(_))));
        assert_eq!(book.list()[0].custom_terms, vec!["falcon".to_owned()]);
        assert!(matches!(
            book.set_custom_terms(&id("ghost"), vec![]),
            Err(StoreError::NotFound(_))
        ));
    }

    #[test]
    fn colours_follow_the_palette_in_order_and_wrap_after_six() {
        let book = book_with(&["a", "b", "c", "d", "e", "f", "g"]);
        let colors: Vec<TagColor> = book.list().iter().map(|t| t.color).collect();

        assert_eq!(colors[..6], TagColor::PALETTE);
        assert_eq!(colors[6], TagColor::Violet);
    }

    #[test]
    fn a_colour_can_be_chosen_at_creation_and_changed_later() {
        let mut book = TagBook::default();
        book.create("acme", Some(TagColor::Steel), t(0)).unwrap();
        assert_eq!(book.get(&id("acme")).unwrap().color, TagColor::Steel);

        book.set_color(&id("acme"), TagColor::Pink).unwrap();

        assert_eq!(book.get(&id("acme")).unwrap().color, TagColor::Pink);
    }

    #[test]
    fn a_new_tag_takes_the_first_palette_colour_nobody_uses() {
        // [a=Violet, b=Pink, c=Teal], then b goes away. The next tag must not
        // repeat Teal, which the count of remaining tags would give.
        let mut book = book_with(&["a", "b", "c"]);
        book.delete(&id("b")).unwrap();
        book.create("d", None, t(5)).unwrap();

        assert_eq!(book.get(&id("d")).unwrap().color, TagColor::Pink);
    }

    #[test]
    fn creation_stores_name_kind_and_time() {
        let mut book = TagBook::default();
        let tag = book.create("ACME Corp", None, t(3)).unwrap().clone();

        assert_eq!(tag.name, "ACME Corp");
        assert_eq!(tag.id.as_str(), "acme-corp");
        assert_eq!(tag.kind, TagKind::Customer);
        assert_eq!(tag.created_at, t(3));
    }

    #[test]
    fn names_are_trimmed_and_blank_or_overlong_names_are_refused() {
        let mut book = TagBook::default();
        assert_eq!(
            book.create("  Globex  ", None, t(0)).unwrap().name,
            "Globex"
        );

        for bad in ["", "   "] {
            assert!(matches!(
                book.create(bad, None, t(0)),
                Err(StoreError::InvalidInput(_))
            ));
        }
        assert!(matches!(
            book.create(&"x".repeat(TAG_NAME_MAX_CHARS + 1), None, t(0)),
            Err(StoreError::InvalidInput(_))
        ));
        assert_eq!(book.list().len(), 1);
    }

    #[test]
    fn a_name_that_matches_an_existing_one_ignoring_case_is_refused() {
        let mut book = book_with(&["ACME"]);

        for dup in ["acme", "Acme", " ACME "] {
            match book.create(dup, None, t(1)) {
                Err(StoreError::InvalidInput(why)) => assert!(why.contains("already"), "{why}"),
                other => panic!("expected a refusal for {dup:?}, got {other:?}"),
            }
        }
        assert_eq!(book.list().len(), 1);
    }

    #[test]
    fn different_names_that_make_the_same_slug_get_different_ids() {
        let mut book = TagBook::default();
        let a = book.create("A&B", None, t(0)).unwrap().id.clone();
        let b = book.create("A B", None, t(1)).unwrap().id.clone();

        assert_eq!(a.as_str(), "a-b");
        assert_eq!(b.as_str(), "a-b-2");
    }

    #[test]
    fn renaming_changes_the_name_and_keeps_the_id_and_colour() {
        let mut book = book_with(&["acme"]);
        let color = book.get(&id("acme")).unwrap().color;

        let tag = book.rename(&id("acme"), "ACME Holdings").unwrap();

        assert_eq!(tag.name, "ACME Holdings");
        assert_eq!(tag.id.as_str(), "acme");
        assert_eq!(tag.color, color);
    }

    #[test]
    fn renaming_to_another_tags_name_is_refused_but_to_its_own_is_fine() {
        let mut book = book_with(&["acme", "globex"]);

        assert!(book.rename(&id("globex"), "ACME").is_err());
        assert!(
            book.rename(&id("acme"), "ACME").is_ok(),
            "only the case changes"
        );
    }

    #[test]
    fn unknown_ids_are_reported() {
        let mut book = TagBook::default();
        let ghost = id("ghost");

        assert!(matches!(
            book.rename(&ghost, "x"),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(
            book.set_color(&ghost, TagColor::Sand),
            Err(StoreError::NotFound(_))
        ));
        assert!(matches!(book.delete(&ghost), Err(StoreError::NotFound(_))));
    }

    #[test]
    fn search_matches_substrings_ignoring_case() {
        let book = book_with(&["ACME Corp", "Globex", "Initech"]);
        let devices = DeviceBook::default();
        let names = |q: &str| -> Vec<String> {
            book.search(q, &devices)
                .into_iter()
                .map(|c| c.tag.name)
                .collect()
        };

        assert_eq!(names("acme"), ["ACME Corp"]);
        assert_eq!(names("X"), ["Globex"]);
        assert_eq!(names("zzz"), Vec::<String>::new());
        assert_eq!(names("").len(), 3);
        assert_eq!(names("  glo ").len(), 1, "the query is trimmed");
    }

    #[test]
    fn search_puts_recently_used_tags_first_then_newest_unused() {
        let book = book_with(&["old", "mid", "new", "unused-a", "unused-b"]);
        let mut devices = DeviceBook::default();
        device_with(&mut devices, "first", &["old"]);
        device_with(&mut devices, "second", &["mid", "old"]);
        device_with(&mut devices, "third", &["new"]);
        let order: Vec<String> = book
            .search("", &devices)
            .into_iter()
            .map(|c| c.tag.id.to_string())
            .collect();

        // The newest device uses "new", before it "mid" and "old"; the others are unused.
        assert_eq!(order, ["new", "mid", "old", "unused-b", "unused-a"]);
    }

    #[test]
    fn search_reports_how_many_devices_use_each_tag() {
        let book = book_with(&["acme", "globex"]);
        let mut devices = DeviceBook::default();
        device_with(&mut devices, "a", &["acme"]);
        device_with(&mut devices, "b", &["acme"]);
        let found = book.search("", &devices);
        let count = |name: &str| {
            found
                .iter()
                .find(|c| c.tag.id.as_str() == name)
                .unwrap()
                .devices_using
        };

        assert_eq!((count("acme"), count("globex")), (2, 0));
    }

    #[test]
    fn create_is_offered_only_for_a_non_empty_query_with_no_exact_match() {
        let book = book_with(&["ACME"]);

        assert!(!book.offers_create(""));
        assert!(!book.offers_create("   "));
        assert!(!book.offers_create("acme"), "an exact match, ignoring case");
        assert!(!book.offers_create(" ACME "));
        assert!(book.offers_create("acm"), "a prefix is not a match");
        assert!(book.offers_create("Globex"));
    }

    #[test]
    fn deleting_reports_the_impact_first() {
        // AC-54: the user is warned before deleting a tag a device carries.
        let book = book_with(&["acme", "globex"]);
        let mut devices = DeviceBook::default();
        device_with(&mut devices, "a", &["acme"]);
        device_with(&mut devices, "b", &["acme", "globex"]);

        assert_eq!(book.impact_of_delete(&id("acme"), &devices), 2);
        assert_eq!(book.impact_of_delete(&id("globex"), &devices), 1);
        assert_eq!(book.impact_of_delete(&id("nobody"), &devices), 0);
    }

    #[test]
    fn delete_removes_the_tag_and_returns_it() {
        let mut book = book_with(&["acme"]);

        assert_eq!(book.delete(&id("acme")).unwrap().name, "acme");
        assert!(book.list().is_empty());
    }

    #[test]
    fn a_new_tag_is_in_the_file_after_a_restart() {
        // AC-54: a tag created now is still there after the app is reopened,
        // with its colour.
        let dir = TempDir::new();
        let mut book = TagBook::default();
        book.create("ACME", Some(TagColor::Teal), t(1)).unwrap();
        book.save(dir.path()).unwrap();

        let reopened = TagBook::load(dir.path()).unwrap();

        assert_eq!(reopened, book);
        assert_eq!(reopened.get(&id("acme")).unwrap().color, TagColor::Teal);
    }

    #[test]
    fn the_file_has_the_documented_keys() {
        let dir = TempDir::new();
        let mut book = TagBook::default();
        book.create("ACME", None, t(1)).unwrap();
        book.save(dir.path()).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(TAGS_FILE)).unwrap())
                .unwrap();
        let tag = &json["tags"][0];

        assert_eq!(json["schema_version"], 1);
        assert_eq!(tag["id"], "acme");
        assert_eq!(tag["name"], "ACME");
        assert_eq!(tag["kind"], "customer");
        assert_eq!(tag["color"], "violet");
        assert!(tag["created_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-11-02T08:00:00"));
    }

    #[test]
    fn a_missing_file_is_an_empty_library() {
        assert!(TagBook::load(TempDir::new().path())
            .unwrap()
            .list()
            .is_empty());
    }

    #[test]
    fn unknown_fields_are_ignored_and_a_newer_schema_is_refused() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(TAGS_FILE),
            r#"{"schema_version":1,"x":1,"tags":[{"id":"a","name":"A","kind":"customer",
               "color":"sand","created_at":"2026-11-01T00:00:00Z","note":"later"}]}"#,
        )
        .unwrap();
        assert_eq!(
            TagBook::load(dir.path()).unwrap().list()[0].color,
            TagColor::Sand
        );

        std::fs::write(
            dir.path().join(TAGS_FILE),
            r#"{"schema_version":2,"tags":[]}"#,
        )
        .unwrap();
        assert!(matches!(
            TagBook::load(dir.path()),
            Err(StoreError::UnsupportedSchema { found: 2, .. })
        ));
    }

    #[test]
    fn a_colour_outside_the_palette_makes_the_file_invalid() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(TAGS_FILE),
            r#"{"schema_version":1,"tags":[{"id":"a","name":"A","kind":"customer",
               "color":"red","created_at":"2026-11-01T00:00:00Z"}]}"#,
        )
        .unwrap();

        assert!(matches!(
            TagBook::load(dir.path()),
            Err(StoreError::InvalidDocument { .. })
        ));
    }

    #[test]
    fn a_file_with_a_duplicate_id_is_refused() {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join(TAGS_FILE),
            r#"{"schema_version":1,"tags":[
              {"id":"a","name":"A","kind":"customer","color":"sand","created_at":"2026-11-01T00:00:00Z"},
              {"id":"a","name":"B","kind":"customer","color":"sand","created_at":"2026-11-01T00:00:00Z"}]}"#,
        )
        .unwrap();

        assert!(matches!(
            TagBook::load(dir.path()),
            Err(StoreError::InvalidDocument { .. })
        ));
    }
}
