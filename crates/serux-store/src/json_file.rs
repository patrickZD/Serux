//! Small versioned JSON documents under `<SERUX_HOME>` (`devices.json`,
//! `tags.json`). Every document has a top-level `schema_version` (DESIGN.md
//! 4.13). Writes go through a temporary file and a rename, so a crash never
//! leaves a half-written document, and unknown fields are ignored on read so an
//! older Serux can open a file a newer one extended.

use std::path::Path;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::StoreError;

/// Write `value` to `path`, replacing any earlier content in one step.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let text = serde_json::to_string_pretty(value).map_err(|e| StoreError::InvalidDocument {
        file: file_name(path),
        why: e.to_string(),
    })?;
    // The temporary file sits next to the target so the rename stays on one
    // volume, which is what makes it a single step.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || "document".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Read `path`. A missing file is `Ok(None)`: the user simply has not saved
/// anything yet. A `schema_version` above `supported` is refused before the
/// rest of the document is parsed.
pub fn read_json<T: DeserializeOwned>(
    path: &Path,
    file_label: &str,
    supported: u32,
) -> Result<Option<T>, StoreError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let invalid = |why: String| StoreError::InvalidDocument {
        file: file_label.to_owned(),
        why,
    };
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| invalid(e.to_string()))?;
    // Check the version before the full parse: a newer file may have a shape
    // this code cannot read, and the useful error is "too new", not a field name.
    let found = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| invalid("schema_version is missing".into()))?;
    if found > u64::from(supported) {
        return Err(StoreError::UnsupportedSchema {
            file: file_label.to_owned(),
            found: u32::try_from(found).unwrap_or(u32::MAX),
            supported,
        });
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|e| invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Doc {
        schema_version: u32,
        names: Vec<String>,
    }

    fn doc() -> Doc {
        Doc {
            schema_version: 1,
            names: vec!["a".into(), "中文".into()],
        }
    }

    #[test]
    fn a_written_document_reads_back_identically() {
        let dir = TempDir::new();
        let path = dir.path().join("x.json");
        write_json(&path, &doc()).unwrap();

        assert_eq!(read_json::<Doc>(&path, "x.json", 1).unwrap(), Some(doc()));
    }

    #[test]
    fn a_missing_file_is_none_not_an_error() {
        let dir = TempDir::new();

        assert_eq!(
            read_json::<Doc>(&dir.path().join("none.json"), "none.json", 1).unwrap(),
            None
        );
    }

    #[test]
    fn rewriting_replaces_the_content_and_leaves_no_temporary_file() {
        let dir = TempDir::new();
        let path = dir.path().join("x.json");
        write_json(&path, &doc()).unwrap();
        let mut changed = doc();
        changed.names = vec!["only".into()];
        write_json(&path, &changed).unwrap();

        assert_eq!(read_json::<Doc>(&path, "x.json", 1).unwrap(), Some(changed));
        let files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(files, ["x.json"]);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let dir = TempDir::new();
        let path = dir.path().join("x.json");
        std::fs::write(
            &path,
            r#"{"schema_version":1,"names":["a"],"added_later":{"k":1}}"#,
        )
        .unwrap();

        assert_eq!(
            read_json::<Doc>(&path, "x.json", 1).unwrap().unwrap().names,
            ["a"]
        );
    }

    #[test]
    fn a_newer_schema_is_refused_and_names_the_file() {
        let dir = TempDir::new();
        let path = dir.path().join("devices.json");
        std::fs::write(&path, r#"{"schema_version":2,"names":[]}"#).unwrap();

        match read_json::<Doc>(&path, "devices.json", 1) {
            Err(StoreError::UnsupportedSchema {
                file,
                found,
                supported,
            }) => {
                assert_eq!((file.as_str(), found, supported), ("devices.json", 2, 1));
            }
            other => panic!("expected UnsupportedSchema, got {other:?}"),
        }
    }

    #[test]
    fn a_newer_schema_is_refused_even_if_the_rest_no_longer_parses() {
        let dir = TempDir::new();
        let path = dir.path().join("x.json");
        std::fs::write(
            &path,
            r#"{"schema_version":9,"names":"not a list any more"}"#,
        )
        .unwrap();

        assert!(matches!(
            read_json::<Doc>(&path, "x.json", 1),
            Err(StoreError::UnsupportedSchema { found: 9, .. })
        ));
    }

    #[test]
    fn broken_documents_are_errors_not_panics() {
        let dir = TempDir::new();
        let path = dir.path().join("x.json");
        for text in ["", "not json", "{}", r#"{"schema_version":1}"#, "[1]"] {
            std::fs::write(&path, text).unwrap();

            assert!(
                matches!(
                    read_json::<Doc>(&path, "x.json", 1),
                    Err(StoreError::InvalidDocument { .. })
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn writing_into_a_missing_folder_is_an_io_error() {
        let dir = TempDir::new();

        assert!(matches!(
            write_json(&dir.path().join("no").join("x.json"), &doc()),
            Err(StoreError::Io(_))
        ));
    }
}
