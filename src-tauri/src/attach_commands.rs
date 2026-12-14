//! Attaching files to a chat message (DESIGN.md 4.17.5, ADR-0064).
//!
//! A path enters Rust only by the person's own action: the file dialog
//! (`attach_pick`) or an OS file drop (`on_drag_drop`). Both register the path
//! in the `AttachRegistry` and give the window a token, never the path. No
//! command here takes a path from the window.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serux_store::attach::{base_name, AttachError, AttachRegistry, Attached};
use serux_store::attach_image::{detect, read_header};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::ai_commands::AiState;

/// A file the window may show a card for. No path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttachedFile {
    pub id: String,
    /// `file` or `image`. An image has no lines and no head.
    pub kind: &'static str,
    pub name: String,
    pub size: u64,
    pub lines: u64,
    pub head: Vec<String>,
    pub media_type: Option<&'static str>,
}

/// A path that was not attached, by its base name and a fixed reason code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AttachRefused {
    pub name: String,
    pub reason: &'static str,
    /// The model that takes no images, for `no_vision`.
    pub model: Option<String>,
}

/// Whether the tab's model takes images, and its name (ADR-0063 I3). `None`
/// for a tab with no usable model: images are refused then too.
pub type Vision = Option<(String, bool)>;

/// What one pick or one drop produced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AttachResult {
    pub files: Vec<AttachedFile>,
    pub refused: Vec<AttachRefused>,
}

fn reason(error: AttachError) -> &'static str {
    match error {
        AttachError::Directory => "directory",
        // An image of one of the four types never gets here (it is an image card); any other
        // image format is just a file that is not text, and has no sentence of its own.
        AttachError::Image => "binary",
        AttachError::ImageTooLarge => "image_too_large",
        AttachError::Binary => "binary",
        AttachError::TooLarge => "too_large",
        AttachError::Empty => "empty",
        AttachError::Unreadable => "unreadable",
    }
}

/// Register each path for the tab that owns `owner`. Blocking: the registry
/// scans every file once.
pub fn register_paths(registry: &AttachRegistry, owner: &str, paths: &[PathBuf]) -> AttachResult {
    register_paths_for(registry, owner, paths, &Some((String::new(), true)))
}

/// `register_paths` for a tab whose model is `vision`: an image is refused
/// before it is read when that model takes none (ADR-0063 I3).
pub fn register_paths_for(
    registry: &AttachRegistry,
    owner: &str,
    paths: &[PathBuf],
    vision: &Vision,
) -> AttachResult {
    let mut result = AttachResult::default();
    for path in paths {
        if let Some(model) = refused_for_vision(path, vision) {
            result.refused.push(AttachRefused {
                name: base_name(path),
                reason: "no_vision",
                model: Some(model),
            });
            continue;
        }
        match registry.register_attachment(path, owner) {
            Ok(Attached::File(info)) => result.files.push(AttachedFile {
                id: info.token,
                kind: "file",
                name: info.name,
                size: info.size,
                lines: info.lines,
                head: info.head,
                media_type: None,
            }),
            Ok(Attached::Image(info)) => result.files.push(AttachedFile {
                id: info.token,
                kind: "image",
                name: info.name,
                size: info.bytes,
                lines: 0,
                head: Vec::new(),
                media_type: Some(info.media_type),
            }),
            Ok(Attached::Pdf(info)) => {
                // Count the pages through pdfium so the `<attached_pdf>` block
                // can name them (DESIGN.md 4.17.6). A missing DLL or a corrupt
                // file leaves the facts at 0; `read_pdf` then reports the error
                // itself when the model reads it.
                if let Ok(path) = registry.pdf_path(&info.token, owner) {
                    if let Ok(facts) = crate::ai_reader::probe_pdf(&path) {
                        registry.set_pdf_facts(&info.token, facts.pages, facts.encrypted);
                    }
                }
                result.files.push(AttachedFile {
                    id: info.token,
                    kind: "pdf",
                    name: info.name,
                    size: info.size,
                    lines: 0,
                    head: Vec::new(),
                    media_type: None,
                });
            }
            Err(error) => result.refused.push(AttachRefused {
                name: base_name(path),
                reason: reason(error),
                model: None,
            }),
        }
    }
    result
}

/// The model name when `path` is an image and `vision` says the model takes none.
fn refused_for_vision(path: &Path, vision: &Vision) -> Option<String> {
    let takes_images = matches!(vision, Some((_, true)));
    if takes_images {
        return None;
    }
    let head = read_header(path)?;
    detect(&head)?;
    Some(vision.as_ref().map(|(m, _)| m.clone()).unwrap_or_default())
}

/// Open the system file dialog and attach what the person chose to the tab
/// `key` (none: the general conversation), as the other AI commands take it. An
/// empty result means the dialog was closed or the tab is not open.
#[tauri::command]
pub async fn attach_pick(
    key: Option<String>,
    app: AppHandle,
    ai: State<'_, AiState>,
) -> Result<AttachResult, String> {
    let Some(owner) = ai.attach_owner(&key) else {
        return Ok(AttachResult::default());
    };
    let picked = app.dialog().file().blocking_pick_files();
    let paths: Vec<PathBuf> = picked
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect();
    let registry = ai.attachments();
    let vision = ai.vision_of(&key);
    tauri::async_runtime::spawn_blocking(move || {
        register_paths_for(&registry, &owner, &paths, &vision)
    })
    .await
    .map_err(|_| "attach_failed".to_owned())
}

/// The pixels of one image of the tab `key`, for the card's thumbnail and the
/// preview. Only the owner tab gets them; any other token, tab or a removed
/// image gets the same fixed failure (ADR-0063 I7). The window shows them from
/// a `blob:` URL.
#[tauri::command]
pub fn attach_image_bytes(
    key: Option<String>,
    id: String,
    ai: State<'_, AiState>,
) -> Result<tauri::ipc::Response, String> {
    image_bytes(&ai, &key, &id).map(tauri::ipc::Response::new)
}

/// The bytes behind `attach_image_bytes`.
pub fn image_bytes(ai: &AiState, key: &Option<String>, id: &str) -> Result<Vec<u8>, String> {
    let owner = ai.attach_owner(key).ok_or_else(|| "gone".to_owned())?;
    let data = ai
        .attachments()
        .image_data(id, &owner)
        .map_err(|_| "gone".to_owned())?;
    Ok(data.bytes.as_ref().clone())
}

/// The person removed an image card: the app lets go of its pixels.
#[tauri::command]
pub fn attach_release(key: Option<String>, id: String, ai: State<'_, AiState>) {
    if let Some(owner) = ai.attach_owner(&key) {
        ai.attachments().forget_image(&id, &owner);
    }
}

/// Tell Rust which tab the window shows, so a file dropped from the OS goes to
/// that tab's conversation. The window calls it whenever its shown tab changes.
#[tauri::command]
pub fn attach_set_target(key: Option<String>, ai: State<'_, AiState>) {
    ai.set_attach_target(key);
}

/// Where the pointer is, in the window's own pixels, while files are dragged
/// over it. The window decides whether it is over the AI panel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct DragPoint {
    pub phase: &'static str,
    pub x: f64,
    pub y: f64,
}

/// The pointer event of a drag, or `None` for a drop (handled separately).
pub fn drag_point(event: &DragDropEvent) -> Option<DragPoint> {
    match event {
        DragDropEvent::Enter { position, .. } | DragDropEvent::Over { position } => {
            Some(DragPoint {
                phase: "over",
                x: position.x,
                y: position.y,
            })
        }
        DragDropEvent::Leave => Some(DragPoint {
            phase: "leave",
            x: 0.0,
            y: 0.0,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
struct DropPayload {
    x: f64,
    y: f64,
    #[serde(flatten)]
    result: AttachResult,
}

/// The window's `DragDrop` event: tell the window where the pointer is, and on
/// a drop register the files off the event thread, for the tab the window last
/// named with `attach_set_target`, and send the tokens.
pub fn on_drag_drop(app: &AppHandle, event: &DragDropEvent) {
    if let Some(point) = drag_point(event) {
        let _ = app.emit("attach-drag", point);
    }
    let DragDropEvent::Drop { paths, position } = event else {
        return;
    };
    let _ = app.emit(
        "attach-drag",
        DragPoint {
            phase: "leave",
            x: 0.0,
            y: 0.0,
        },
    );
    let (app, paths, at) = (app.clone(), paths.clone(), *position);
    tauri::async_runtime::spawn_blocking(move || {
        let ai = app.state::<AiState>();
        // No open target tab: nothing to attach to, and nothing is shown.
        let Some(owner) = ai.drop_owner() else {
            return;
        };
        let key = ai.attach_target_key();
        let vision = ai.vision_of(&key);
        let result = register_paths_for(&ai.attachments(), &owner, &paths, &vision);
        let _ = app.emit(
            "attach-drop",
            DropPayload {
                x: at.x,
                y: at.y,
                result,
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn temp(name: &str, bytes: &[u8]) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("serux-attach-cmd-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join(name);
        std::fs::write(&file, bytes).expect("file");
        (dir, file)
    }

    #[test]
    fn attach_a_dropped_text_file_becomes_a_card_without_its_path() {
        let (dir, file) = temp("boot.log", b"one\ntwo\n");
        let registry = AttachRegistry::new();

        let got = register_paths(&registry, "tab-a", &[file]);

        assert_eq!(got.files.len(), 1);
        assert_eq!(got.files[0].name, "boot.log");
        assert_eq!(got.files[0].lines, 2);
        let shown = serde_json::to_string(&got).expect("json");
        let root = dir.to_string_lossy().replace('\\', "\\\\");
        assert!(!shown.contains(&root), "{shown}");
        assert!(!shown.contains("path"), "{shown}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn attach_each_refusal_has_its_own_code_and_a_base_name_only() {
        let (dir, text) = temp("a.log", b"x\n");
        // Only four image types are images now; a bitmap is just a binary file.
        let (_, image) = temp("p.bmp", b"BM\0\0\0\0");
        let (_, binary) = temp("b.bin", b"ab\0cd");
        let (_, empty) = temp("e.log", b"");
        let missing = dir.join("none.log");
        let registry = AttachRegistry::new();

        let got = register_paths(
            &registry,
            "tab-a",
            &[text, image, binary, empty, dir.clone(), missing],
        );

        let codes: Vec<(&str, &str)> = got
            .refused
            .iter()
            .map(|r| (r.name.as_str(), r.reason))
            .collect();
        assert_eq!(got.files.len(), 1);
        assert_eq!(
            codes,
            [
                ("p.bmp", "binary"),
                ("b.bin", "binary"),
                ("e.log", "empty"),
                (
                    dir.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                    "directory"
                ),
                ("none.log", "unreadable"),
            ]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn attach_the_pointer_events_carry_only_a_position() {
        use tauri::PhysicalPosition;
        let over = DragDropEvent::Over {
            position: PhysicalPosition::new(10.0, 20.0),
        };
        assert_eq!(
            drag_point(&over),
            Some(DragPoint {
                phase: "over",
                x: 10.0,
                y: 20.0
            })
        );
        assert_eq!(
            drag_point(&DragDropEvent::Leave).map(|p| p.phase),
            Some("leave")
        );
        let drop = DragDropEvent::Drop {
            paths: vec![PathBuf::from("C:\\secret\\a.log")],
            position: PhysicalPosition::new(1.0, 2.0),
        };
        assert_eq!(drag_point(&drop), None);
    }

    #[test]
    fn attach_the_tool_reader_reads_lines_and_says_gone_for_a_changed_file() {
        use serux_agent::tools::{AttachFail, AttachmentReader};
        let (dir, file) = temp("t.log", b"alpha\nbeta\ngamma\n");
        let registry = Arc::new(AttachRegistry::new());
        let id = register_paths(&registry, "tab-a", std::slice::from_ref(&file))
            .files
            .remove(0)
            .id;
        let tools = crate::ai_reader::AttachTools::new(registry, "tab-a");

        let slice = tools.read(&id, 2, 5).expect("read");
        assert_eq!(slice.lines, vec!["beta", "gamma"]);
        assert_eq!(slice.name, "t.log");
        let found = tools.search(&id, "gam", 5, &mut || false).expect("search");
        assert_eq!(found.hits, vec![(3, "gamma".to_owned())]);
        assert!(matches!(tools.read("unknown", 1, 1), Err(AttachFail::Gone)));

        std::fs::write(&file, b"alpha\nbeta\ngamma\ndelta, appended\n").unwrap();
        assert!(matches!(tools.read(&id, 1, 1), Err(AttachFail::Gone)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn attach_another_tabs_token_is_the_same_answer_as_a_missing_one() {
        use serux_agent::tools::{AttachFail, AttachmentReader};
        let (dir, file) = temp(
            "own.log",
            b"alpha
beta
",
        );
        let registry = Arc::new(AttachRegistry::new());
        let id = register_paths(&registry, "tab-a", std::slice::from_ref(&file))
            .files
            .remove(0)
            .id;
        let other = crate::ai_reader::AttachTools::new(registry, "tab-b");

        let read = other.read(&id, 1, 5);
        let missing = other.read("0123456789abcdef0123456789abcdef", 1, 5);
        assert!(matches!(read, Err(AttachFail::Gone)));
        assert!(matches!(missing, Err(AttachFail::Gone)));
        let search = other.search(&id, "alpha", 5, &mut || false);
        let search_missing =
            other.search("0123456789abcdef0123456789abcdef", "alpha", 5, &mut || {
                false
            });
        assert!(matches!(search, Err(AttachFail::Gone)));
        assert!(matches!(search_missing, Err(AttachFail::Gone)));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn attach_each_tab_reads_its_own_file_and_the_same_file_gets_two_tokens() {
        use serux_agent::tools::AttachmentReader;
        let (dir, file) = temp(
            "same.log",
            b"alpha
beta
",
        );
        let registry = Arc::new(AttachRegistry::new());
        let a = register_paths(&registry, "tab-a", std::slice::from_ref(&file))
            .files
            .remove(0)
            .id;
        let b = register_paths(&registry, "tab-b", std::slice::from_ref(&file))
            .files
            .remove(0)
            .id;
        assert_ne!(a, b);
        let tools_a = crate::ai_reader::AttachTools::new(registry.clone(), "tab-a");
        let tools_b = crate::ai_reader::AttachTools::new(registry, "tab-b");

        assert_eq!(
            tools_a.read(&a, 1, 1).expect("a reads a").lines,
            vec!["alpha"]
        );
        assert_eq!(
            tools_b.read(&b, 2, 1).expect("b reads b").lines,
            vec!["beta"]
        );
        assert!(tools_a.read(&b, 1, 1).is_err());
        assert!(tools_b.read(&a, 1, 1).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn png_file(name: &str) -> PathBuf {
        // The PNG signature, a header chunk with an 8 by 8 size, no pixels.
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R']);
        bytes.extend_from_slice(&[0, 0, 0, 8, 0, 0, 0, 8, 8, 6, 0, 0, 0]);
        temp(name, &bytes).1
    }

    #[test]
    fn image_a_dropped_image_becomes_an_image_card_without_its_path() {
        let file = png_file("shot.png");
        let registry = AttachRegistry::new();
        let vision = Some(("gpt".to_owned(), true));

        let got = register_paths_for(&registry, "tab-a", std::slice::from_ref(&file), &vision);

        assert_eq!(got.files.len(), 1, "{got:?}");
        assert_eq!(got.files[0].kind, "image");
        assert_eq!(got.files[0].name, "shot.png");
        assert_eq!(got.files[0].media_type, Some("image/png"));
        assert!(got.files[0].head.is_empty());
        let shown = format!("{got:?}");
        assert!(!shown.contains(&*file.parent().unwrap().to_string_lossy()));
    }

    #[test]
    fn image_a_model_without_vision_refuses_the_image_and_makes_no_card() {
        let file = png_file("shot.png");
        let registry = AttachRegistry::new();

        for vision in [Some(("claude-x".to_owned(), false)), None] {
            let got = register_paths_for(&registry, "tab-a", std::slice::from_ref(&file), &vision);
            assert!(got.files.is_empty());
            assert_eq!(got.refused[0].reason, "no_vision");
            assert_eq!(got.refused[0].name, "shot.png");
            let model = vision.map(|v| v.0).unwrap_or_default();
            assert_eq!(got.refused[0].model, Some(model));
        }
    }

    #[test]
    fn image_a_text_file_is_still_accepted_when_the_model_has_no_vision() {
        let (_, file) = temp("notes.png", b"plain text named like an image\n");
        let registry = AttachRegistry::new();

        let got = register_paths_for(&registry, "tab-a", &[file], &Some(("m".into(), false)));

        assert_eq!(got.files.len(), 1, "{got:?}");
        assert_eq!(got.files[0].kind, "file");
    }

    #[test]
    fn image_a_folder_is_refused_as_a_directory() {
        let (dir, _) = temp("x.txt", b"x");
        let registry = AttachRegistry::new();

        let got = register_paths(&registry, "tab-a", &[dir]);

        assert_eq!(got.refused[0].reason, "directory");
    }
}
