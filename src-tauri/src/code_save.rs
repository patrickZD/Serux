//! Saving a code block of an AI answer to a file (T158, DESIGN.md 3.6.6).
//!
//! The window sends the text and a suggested name, never a path: the system save
//! dialog is opened from this side, so the person chooses where the file goes.
//! The file holds the text as UTF-8 without a BOM, byte for byte.

use std::path::Path;

use serde::Serialize;
use tauri_plugin_dialog::DialogExt;

/// A code block larger than this is not saved. A reply never holds this much code.
pub const CODE_MAX_BYTES: usize = 1 << 20;

/// Error sent to the window. Fixed sentences: no paths, no system text.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct CodeSaveError {
    pub message: &'static str,
}

/// The name the dialog starts with, made safe: no folders, no characters
/// Windows refuses. An empty result falls back to `code.txt`.
pub fn safe_code_name(name: &str) -> String {
    // Only the last path component counts: a name cannot choose a folder.
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| match c {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "code.txt".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Write `text` to `path` exactly as it is.
pub fn write_code_to(text: &str, path: &Path) -> Result<(), CodeSaveError> {
    // The system text of an I/O error carries the path, so none of it is sent.
    std::fs::write(path, text.as_bytes()).map_err(|_| CodeSaveError {
        message: "could not save the file",
    })
}

/// Ask where to save the block, then write it. `false` means the person closed
/// the dialog; nothing is written then and it is not an error.
#[tauri::command]
pub async fn code_save(
    app: tauri::AppHandle,
    text: String,
    suggested_name: String,
) -> Result<bool, CodeSaveError> {
    if text.len() > CODE_MAX_BYTES {
        return Err(CodeSaveError {
            message: "this code block is too large to save",
        });
    }
    let picked = app
        .dialog()
        .file()
        .set_file_name(safe_code_name(&suggested_name))
        .blocking_save_file();
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(false);
    };
    write_code_to(&text, &path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("serux-code-save-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("create temp dir");
            Self(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_code_writes_the_text_byte_for_byte() {
        let d = Dir::new("bytes");
        let path = d.0.join("a.sh");
        let text = "echo \"héllo\"\r\n\tline two\n中文";
        write_code_to(text, &path).expect("write");
        let got = std::fs::read(&path).expect("read back");
        assert_eq!(got, text.as_bytes());
        assert!(!got.starts_with(&[0xEF, 0xBB, 0xBF]), "no BOM");
    }

    #[test]
    fn save_code_adds_no_trailing_newline() {
        let d = Dir::new("tail");
        let path = d.0.join("b.txt");
        write_code_to("ls", &path).expect("write");
        assert_eq!(std::fs::read(&path).expect("read back"), b"ls");
    }

    #[test]
    fn save_code_error_names_no_path() {
        let d = Dir::new("err");
        let path = d.0.join("missing-folder").join("c.txt");
        let err = write_code_to("x", &path).expect_err("folder is missing");
        assert!(!err.message.contains("missing-folder"));
        assert!(!err.message.contains(&d.0.to_string_lossy().to_string()));
    }

    #[test]
    fn save_code_name_cannot_name_a_folder_or_use_forbidden_characters() {
        assert_eq!(safe_code_name("code.sh"), "code.sh");
        assert_eq!(safe_code_name("..\\..\\evil:name?.sh"), "evil_name_.sh");
        assert_eq!(safe_code_name("a/b.sh"), "b.sh");
        assert_eq!(safe_code_name("  "), "code.txt");
        assert_eq!(safe_code_name("..."), "code.txt");
        assert_eq!(safe_code_name("x\u{0}y.txt"), "x_y.txt");
    }
}
