//! The conversation history commands (T76, DESIGN.md 4.9.13, AC-96): list and
//! search, details, resume, delete, clear. The window sends ids and search
//! words, never paths; every id is checked before it is joined to a path. All
//! disk work runs on the blocking pool, and nothing here touches a terminal
//! (RL-06).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::Serialize;
use serux_agent::{ResumeError, ResumeOutcome};
use serux_store::conversation::{self, ConversationMeta, ResumedFrom};
use serux_store::conversation_list::{self, Filter, ListItem};
use serux_store::retention::size_of;
use serux_store::StoreError;
use serux_types::ids::DeviceId;

use crate::ai_commands::AiState;
use crate::conversation_sink::ConversationFiles;

/// Why a command did not do what was asked. Never carries a path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandError {
    /// The id is not `YYYYMMDD-HHMMSS-xxxx`.
    InvalidId,
    /// A search word, page size, cursor or device the commands refuse.
    InvalidInput {
        field: String,
    },
    NotFound,
    /// `meta.json` is missing, damaged or newer than this program.
    Unreadable,
    /// The conversation is the open one: start a new one first.
    InUse,
    /// The command works on the open conversation and this is another one.
    NotOpen,
    /// The disk refused. The window shows one general sentence.
    Failed,
}

/// Why `conversation_resume` did not switch the tab's conversation. Every kind
/// carries a `kind` field, as `RollbackError`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ResumeRefusal {
    /// `unknown_connection`: the key is not an open serial or SSH connection.
    Key(crate::conversation_hub::KeyError),
    /// `in_use`: another tab, or the inline chat, has the conversation open
    /// (ADR-0062). Two writers would break its event chain.
    Files(CommandError),
    Resume(ResumeError),
}

/// Which `conversation_list` request is the newest. A newer request makes the
/// older one stop (DESIGN.md 4.9.13), so typing does not pile searches up.
#[derive(Default)]
pub struct SearchRegistry {
    latest: AtomicU64,
}

/// One request's view of the registry.
pub struct Ticket<'a> {
    registry: &'a SearchRegistry,
    id: u64,
}

impl SearchRegistry {
    /// `id` is now the newest request.
    pub fn begin(&self, id: u64) -> Ticket<'_> {
        self.latest.store(id, Ordering::SeqCst);
        Ticket { registry: self, id }
    }
}

impl Ticket<'_> {
    /// A newer request has arrived since this one began.
    pub fn superseded(&self) -> bool {
        self.registry.latest.load(Ordering::SeqCst) != self.id
    }
}

/// The arguments of `conversation_list`.
#[derive(Debug, Clone, Default)]
pub struct ListArgs {
    pub device: Option<String>,
    pub query: Option<String>,
    pub limit: usize,
    pub cursor: Option<String>,
    pub request_id: Option<u64>,
}

/// One page. `cancelled` means a newer request replaced this one: no items,
/// not an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListReply {
    pub items: Vec<ListItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub partial: bool,
    pub cancelled: bool,
}

/// `meta.json` for the window, plus the size of the directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetaReply {
    pub id: String,
    pub title: String,
    pub device_ids: Vec<DeviceId>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: time::OffsetDateTime,
    pub last_endpoint_id: Option<String>,
    pub last_model: Option<String>,
    pub turns: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<ResumedFrom>,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeleteReply {
    pub removed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClearReply {
    pub removed: usize,
    /// Directory names only.
    pub failed: Vec<String>,
}

fn invalid(field: &str) -> CommandError {
    CommandError::InvalidInput {
        field: field.to_owned(),
    }
}

pub(crate) fn from_store(e: StoreError) -> CommandError {
    match e {
        StoreError::InvalidInput(field) => CommandError::InvalidInput { field },
        StoreError::NotFound(_) => CommandError::NotFound,
        _ => CommandError::Failed,
    }
}

/// The directory of a conversation: a real directory with a valid id. A link
/// is not a conversation and is never followed.
fn real_dir(home: &Path, id: &str) -> Result<PathBuf, CommandError> {
    let dir = conversation::conversation_path(home, id).map_err(|_| CommandError::InvalidId)?;
    match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() && !m.is_symlink() => Ok(dir),
        _ => Err(CommandError::NotFound),
    }
}

/// The list, or the search when there is a query. A request that a newer one
/// replaced ends as `cancelled`, with nothing in it.
fn run_list(
    home: &Path,
    args: &ListArgs,
    ticket: Option<&Ticket<'_>>,
) -> Result<ListReply, CommandError> {
    let device = match args.device.as_deref() {
        Some(d) => Some(DeviceId::new(d).map_err(|_| invalid("device"))?),
        None => None,
    };
    let filter = Filter {
        device: device.as_ref(),
        limit: args.limit,
        cursor: args.cursor.as_deref(),
    };
    let found = match args.query.as_deref() {
        Some(query) => {
            let mut stop = || ticket.is_some_and(Ticket::superseded);
            conversation_list::search(home, &filter, query, &mut stop)
        }
        None => conversation_list::list(home, &filter),
    };
    match found {
        Ok(page) => Ok(ListReply {
            items: page.items,
            next_cursor: page.next_cursor,
            partial: page.partial,
            cancelled: false,
        }),
        Err(StoreError::SearchCancelled) => Ok(ListReply {
            items: Vec::new(),
            next_cursor: None,
            partial: false,
            cancelled: true,
        }),
        Err(e) => Err(from_store(e)),
    }
}

/// The summary of one conversation and the size of its directory.
pub fn conversation_meta(home: &Path, id: &str) -> Result<MetaReply, CommandError> {
    let dir = real_dir(home, id)?;
    let meta: ConversationMeta =
        conversation::read_meta(&dir).map_err(|_| CommandError::Unreadable)?;
    Ok(MetaReply {
        id: meta.id,
        title: meta.title,
        device_ids: meta.device_ids,
        created_at: meta.created_at,
        updated_at: meta.updated_at,
        last_endpoint_id: meta.last_endpoint_id,
        last_model: meta.last_model,
        turns: meta.turns,
        resumed_from: meta.resumed_from,
        bytes: size_of(&dir),
    })
}

/// Delete one conversation directory, not following links. The open
/// conversation is `InUse`. A conversation that is not there is not an error.
pub fn delete_conversation(
    files: &ConversationFiles,
    id: &str,
) -> Result<DeleteReply, CommandError> {
    delete_conversation_in(&[files], id)
}

/// Run `f` while `id` is open in none of `open`: the side panel's files and the
/// inline chat's (T149). The locks are taken in the order given, the side panel's
/// first, everywhere this is called.
fn with_inactive_in<R>(
    open: &[&ConversationFiles],
    id: &str,
    f: impl FnOnce() -> R,
) -> Result<R, crate::conversation_sink::InUse> {
    match open.split_first() {
        None => Ok(f()),
        Some((first, rest)) => first.with_inactive(id, || with_inactive_in(rest, id, f))?,
    }
}

/// `delete_conversation`, leaving alone a conversation open in any of `open`.
/// `open` is never empty: its first entry gives the home directory.
pub fn delete_conversation_in(
    open: &[&ConversationFiles],
    id: &str,
) -> Result<DeleteReply, CommandError> {
    let home = open.first().ok_or(CommandError::Failed)?.home();
    let dir = match real_dir(home, id) {
        Ok(dir) => dir,
        Err(CommandError::NotFound) => return Ok(DeleteReply { removed: false }),
        Err(e) => return Err(e),
    };
    with_inactive_in(open, id, || std::fs::remove_dir_all(&dir))
        .map_err(|_| CommandError::InUse)?
        .map_err(|_| CommandError::Failed)?;
    Ok(DeleteReply { removed: true })
}

/// Delete every conversation directory except the open one. A directory that
/// cannot be deleted is named in `failed` and the rest carry on.
pub fn clear_conversations(files: &ConversationFiles) -> Result<ClearReply, CommandError> {
    clear_conversations_in(&[files])
}

/// `clear_conversations`, leaving alone every conversation open in `open`.
pub fn clear_conversations_in(open: &[&ConversationFiles]) -> Result<ClearReply, CommandError> {
    let home = open.first().ok_or(CommandError::Failed)?.home();
    let mut reply = ClearReply {
        removed: 0,
        failed: Vec::new(),
    };
    for id in conversation::all_ids(home).map_err(from_store)? {
        let Ok(dir) = real_dir(home, &id) else {
            continue;
        };
        match with_inactive_in(open, &id, || std::fs::remove_dir_all(&dir)) {
            Err(_) => {}
            Ok(Ok(())) => reply.removed += 1,
            Ok(Err(_)) => reply.failed.push(id),
        }
    }
    Ok(reply)
}

mod commands {
    use super::*;
    use tauri::async_runtime::spawn_blocking;
    use tauri::State;

    #[tauri::command]
    pub async fn conversation_list(
        device: Option<String>,
        query: Option<String>,
        limit: usize,
        cursor: Option<String>,
        request_id: Option<u64>,
        files: State<'_, Arc<ConversationFiles>>,
        registry: State<'_, Arc<SearchRegistry>>,
    ) -> Result<ListReply, CommandError> {
        let args = ListArgs {
            device,
            query,
            limit,
            cursor,
            request_id,
        };
        let (files, registry) = (files.inner().clone(), registry.inner().clone());
        // The newest request is recorded now, not when the pool gets to it, so
        // an older search that is already running sees it at once.
        let ticket_id = args.request_id.map(|id| registry.begin(id).id);
        spawn_blocking(move || {
            let ticket = ticket_id.map(|id| Ticket {
                registry: &registry,
                id,
            });
            run_list(files.home(), &args, ticket.as_ref())
        })
        .await
        .unwrap_or(Err(CommandError::Failed))
    }

    #[tauri::command]
    pub async fn conversation_get_meta(
        id: String,
        files: State<'_, Arc<ConversationFiles>>,
    ) -> Result<MetaReply, CommandError> {
        let files = files.inner().clone();
        spawn_blocking(move || conversation_meta(files.home(), &id))
            .await
            .unwrap_or(Err(CommandError::Failed))
    }

    /// The conversation of the tab `key` switches to `id` (DESIGN.md 4.9.13,
    /// resume; ADR-0062 B10). The window learns of it from the event stream;
    /// the reply carries the snapshot. A conversation open in another tab or
    /// in the inline chat is `in_use`.
    #[tauri::command]
    pub async fn conversation_resume(
        key: Option<String>,
        id: String,
        endpoint_id: Option<String>,
        inline: State<'_, crate::inline_chat::InlineChat>,
        ai: State<'_, AiState>,
    ) -> Result<ResumeOutcome, ResumeRefusal> {
        let (ai, inline) = (ai.inner().clone(), inline.inner().clone());
        spawn_blocking(move || ai.resume(&key, &id, endpoint_id.as_deref(), &[inline.files()]))
            .await
            .unwrap_or(Err(ResumeRefusal::Resume(ResumeError::Unreadable)))
    }

    /// The side panel's open conversation and the inline chat's are left alone.
    #[tauri::command]
    pub async fn conversation_delete(
        id: String,
        files: State<'_, Arc<ConversationFiles>>,
        inline: State<'_, crate::inline_chat::InlineChat>,
        ai: State<'_, AiState>,
    ) -> Result<DeleteReply, CommandError> {
        let (files, inline) = (files.inner().clone(), inline.inner().clone());
        let tabs = ai.tab_files();
        spawn_blocking(move || {
            let mut open: Vec<&ConversationFiles> = vec![&files, inline.files()];
            open.extend(tabs.iter().map(|t| &**t));
            delete_conversation_in(&open, &id)
        })
        .await
        .unwrap_or(Err(CommandError::Failed))
    }

    #[tauri::command]
    pub async fn conversation_clear_all(
        files: State<'_, Arc<ConversationFiles>>,
        inline: State<'_, crate::inline_chat::InlineChat>,
        ai: State<'_, AiState>,
    ) -> Result<ClearReply, CommandError> {
        let (files, inline) = (files.inner().clone(), inline.inner().clone());
        let tabs = ai.tab_files();
        spawn_blocking(move || {
            let mut open: Vec<&ConversationFiles> = vec![&files, inline.files()];
            open.extend(tabs.iter().map(|t| &**t));
            clear_conversations_in(&open)
        })
        .await
        .unwrap_or(Err(CommandError::Failed))
    }
}

pub use commands::*;
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use serux_store::chat::{ChatTurn, ChatWriter};
    use serux_store::conversation::{create_with, read_meta, write_meta, CHAT_FILE};
    use serux_store::testutil::TempDir;
    use time::macros::datetime;
    use time::OffsetDateTime;

    use crate::conversation_sink::Active;

    const NOW: OffsetDateTime = datetime!(2026-11-22 10:00:00 UTC);

    struct Rig {
        home: TempDir,
        files: ConversationFiles,
        registry: SearchRegistry,
    }

    fn rig() -> Rig {
        let home = TempDir::new();
        let files = ConversationFiles::new(home.path().to_path_buf());
        Rig {
            home,
            files,
            registry: SearchRegistry::default(),
        }
    }

    impl Rig {
        /// A finished conversation with one question.
        fn conversation(&self, suffix: u16, title: &str, words: &str) -> String {
            let at = NOW + time::Duration::minutes(i64::from(suffix));
            let dir = create_with(self.home.path(), at, &mut || suffix).unwrap();
            let mut meta = read_meta(&dir.path).unwrap();
            meta.title = title.to_owned();
            meta.turns = 1;
            meta.updated_at = at;
            write_meta(&dir.path, &meta).unwrap();
            let turn = ChatTurn {
                ts: at,
                turn: 1,
                endpoint: "ep",
                model: "m",
            };
            let mut chat = ChatWriter::open(&dir.path.join(CHAT_FILE)).unwrap();
            let body = json!({"messages": [{"role": "user", "content": [{"type": "text", "text": words}]}]});
            chat.append_out(&turn, "p1", &body, &[]).unwrap();
            dir.id
        }

        fn path(&self, id: &str) -> PathBuf {
            conversation::conversations_root(self.home.path()).join(id)
        }

        /// Make `id` the open conversation.
        fn open(&self, id: &str) {
            let active = Active::open(self.path(id), id, true).unwrap();
            self.files.swap(Some(active));
        }

        fn list(&self, args: &ListArgs) -> Result<ListReply, CommandError> {
            let ticket = args.request_id.map(|id| self.registry.begin(id));
            run_list(self.home.path(), args, ticket.as_ref())
        }
    }

    fn page() -> ListArgs {
        ListArgs {
            limit: 50,
            ..ListArgs::default()
        }
    }

    #[test]
    fn conversation_commands_an_id_that_is_not_an_id_is_refused_and_nothing_is_touched() {
        let r = rig();
        let outside = r.home.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), "keep").unwrap();
        let kept = r.conversation(1, "t", "w");

        for bad in ["", "..", "../outside", "20261122-100000-ABCD", "x/../y"] {
            let deleted = delete_conversation(&r.files, bad);
            assert_eq!(deleted, Err(CommandError::InvalidId), "{bad}");
            let meta = conversation_meta(r.home.path(), bad);
            assert_eq!(meta, Err(CommandError::InvalidId), "{bad}");
        }

        assert!(outside.join("keep.txt").is_file() && r.path(&kept).is_dir());
    }

    #[test]
    fn conversation_commands_delete_removes_a_conversation_and_a_second_delete_is_quiet() {
        let r = rig();
        let id = r.conversation(1, "t", "w");

        let first = delete_conversation(&r.files, &id);
        let second = delete_conversation(&r.files, &id);

        assert_eq!(first, Ok(DeleteReply { removed: true }));
        assert_eq!(second, Ok(DeleteReply { removed: false }));
        assert!(!r.path(&id).exists());
    }

    #[test]
    fn conversation_commands_the_open_conversation_is_in_use_and_stays_whole() {
        let r = rig();
        let id = r.conversation(1, "t", "w");
        let other = r.conversation(2, "t", "w");
        r.open(&id);

        assert_eq!(delete_conversation(&r.files, &id), Err(CommandError::InUse));
        let removed_other = delete_conversation(&r.files, &other);

        assert_eq!(removed_other, Ok(DeleteReply { removed: true }));
        assert!(r.path(&id).join(CHAT_FILE).is_file());
        r.files.release();
        assert_eq!(
            delete_conversation(&r.files, &id),
            Ok(DeleteReply { removed: true })
        );
    }

    #[test]
    fn conversation_commands_clear_all_keeps_the_open_conversation_and_what_is_not_one() {
        let r = rig();
        let open = r.conversation(1, "t", "w");
        r.conversation(2, "t", "w");
        let broken = r.conversation(3, "t", "w");
        std::fs::write(r.path(&broken).join("meta.json"), "{ nope").unwrap();
        let root = conversation::conversations_root(r.home.path());
        std::fs::create_dir_all(root.join("notes")).unwrap();
        r.open(&open);

        let reply = clear_conversations(&r.files).unwrap();

        assert_eq!((reply.removed, reply.failed.len()), (2, 0));
        assert!(r.path(&open).is_dir() && root.join("notes").is_dir());
        assert!(!r.path(&broken).exists());
    }

    /// A link named like a conversation that leads to `target`. `None` when
    /// this machine does not let the test create links.
    fn link_named(r: &Rig, id: &str, target: &Path) -> Option<()> {
        let link = r.path(id);
        std::fs::create_dir_all(link.parent()?).ok()?;
        // A junction needs no privilege, and `symlink_metadata` reports it as a
        // link too, so it stands in for a symbolic link here.
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(target)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|_| ());
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, &link).ok();
        made
    }

    #[test]
    fn conversation_commands_a_link_named_like_a_conversation_is_not_followed() {
        let r = rig();
        let outside = r.home.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep.txt"), "keep").unwrap();
        let id = "20261122-100000-beef";
        if link_named(&r, id, &outside).is_none() {
            eprintln!("skipped: this machine does not allow creating links");
            return;
        }

        let deleted = delete_conversation(&r.files, id);
        let cleared = clear_conversations(&r.files).unwrap();
        let meta = conversation_meta(r.home.path(), id);

        assert_eq!(deleted, Ok(DeleteReply { removed: false }));
        assert_eq!(cleared.removed, 0);
        assert_eq!(meta, Err(CommandError::NotFound));
        assert!(outside.join("keep.txt").is_file());
    }

    /// Keeps `dir` from being deleted until dropped.
    fn pin(dir: &Path) -> Box<dyn std::any::Any> {
        let file = dir.join("pinned.bin");
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Share mode 1 is read-only sharing: a delete is refused while open.
            let held = std::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .share_mode(1)
                .open(&file)
                .unwrap();
            Box::new(held)
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&file, "x").unwrap();
            let before = std::fs::metadata(dir).unwrap().permissions();
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            struct Restore(PathBuf, std::fs::Permissions);
            impl Drop for Restore {
                fn drop(&mut self) {
                    let _ = std::fs::set_permissions(&self.0, self.1.clone());
                }
            }
            Box::new(Restore(dir.to_path_buf(), before))
        }
    }

    #[test]
    fn conversation_commands_clear_all_names_a_directory_it_cannot_delete_and_goes_on() {
        let r = rig();
        let stuck = r.conversation(1, "t", "w");
        let fine = r.conversation(2, "t", "w");
        let _held = pin(&r.path(&stuck));

        let reply = clear_conversations(&r.files).unwrap();

        assert_eq!(reply.failed, vec![stuck.clone()]);
        assert_eq!(reply.removed, 1);
        assert!(!r.path(&fine).exists());
        let text = serde_json::to_string(&reply).unwrap();
        assert!(
            !text.contains(r.home.path().to_str().unwrap()),
            "no path: {text}"
        );
    }

    #[test]
    fn conversation_commands_meta_gives_the_summary_and_the_size_and_refuses_a_damaged_one() {
        let r = rig();
        let id = r.conversation(1, "Boot loop", "a question");
        let damaged = r.conversation(2, "t", "w");
        std::fs::write(r.path(&damaged).join("meta.json"), "{ nope").unwrap();

        let meta = conversation_meta(r.home.path(), &id).unwrap();

        assert_eq!((meta.title.as_str(), meta.turns), ("Boot loop", 1));
        assert_eq!(meta.bytes, size_of(&r.path(&id)));
        assert!(meta.bytes > 0);
        assert_eq!(
            conversation_meta(r.home.path(), &damaged),
            Err(CommandError::Unreadable)
        );
        assert_eq!(
            conversation_meta(r.home.path(), "20261122-100000-0000"),
            Err(CommandError::NotFound)
        );
    }

    #[test]
    fn conversation_commands_a_search_that_a_newer_request_replaced_returns_nothing_and_no_error() {
        let r = rig();
        r.conversation(1, "needle in the title", "w");
        let older = ListArgs {
            query: Some("needle".into()),
            request_id: Some(1),
            ..page()
        };
        let old_ticket = r.registry.begin(1);
        let _newer = r.registry.begin(2);

        let stale = run_list(r.home.path(), &older, Some(&old_ticket)).unwrap();
        let fresh = r
            .list(&ListArgs {
                request_id: Some(3),
                ..older
            })
            .unwrap();

        assert!(stale.cancelled && stale.items.is_empty());
        assert!(!fresh.cancelled);
        assert_eq!(fresh.items.len(), 1);
        assert!(old_ticket.superseded());
    }

    #[test]
    fn conversation_commands_list_refuses_a_bad_device_a_bad_query_and_a_bad_page() {
        let r = rig();
        let bad = |args: ListArgs| r.list(&args).unwrap_err();

        let device = bad(ListArgs {
            device: Some("../x".into()),
            ..page()
        });
        let query = bad(ListArgs {
            query: Some("  ".into()),
            ..page()
        });
        let limit = bad(ListArgs { limit: 0, ..page() });
        let cursor = bad(ListArgs {
            cursor: Some("junk".into()),
            ..page()
        });

        for (e, field) in [
            (device, "device"),
            (query, "query"),
            (limit, "limit"),
            (cursor, "cursor"),
        ] {
            assert_eq!(
                e,
                CommandError::InvalidInput {
                    field: field.into()
                }
            );
        }
    }

    #[test]
    fn conversation_commands_list_serializes_in_the_window_shape() {
        let r = rig();
        r.conversation(1, "t", "w");

        let reply = r.list(&page()).unwrap();
        let json = serde_json::to_value(&reply).unwrap();

        assert_eq!(json["cancelled"], false);
        assert!(json["items"][0]["deviceIds"].is_array());
        assert!(json["items"][0]["updatedAt"].is_string());
        assert!(json.get("nextCursor").is_none());
    }
}
