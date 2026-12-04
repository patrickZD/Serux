//! The timeline tab's read commands (DESIGN.md 3.1.21, F-AUD-02, AC-214, AC-215).
//!
//! The window names a session by its directory name; the path is found here after the name
//! is checked (`session_dir::open`), as for the record commands. Nothing is written: an index
//! is built in memory by a background thread and dropped with `timeline_close`. A failure to
//! read only fails this tab; the manual terminal and the record writers do not know about it
//! (RL-06).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serux_store::session_dir;
use serux_store::timeline::{Filter, Page, Timeline, PAGE_ROWS};

/// How often the files are looked at again while the tab is open (`<TIMELINE_REFRESH_MS>`).
pub const REFRESH_MS: u64 = 1000;
/// Lines indexed per lock hold, so a page can be asked for between two steps.
const STEP_LINES: usize = 2000;

/// Fixed sentences for the window; no path and no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct TimelineError {
    pub kind: &'static str,
}

/// What `timeline_open` tells the window.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub total: usize,
    pub connections: Vec<String>,
    pub indexing: bool,
}

struct Open {
    timeline: Arc<Mutex<Timeline>>,
    /// Set to stop the refresh thread when the tab closes.
    stop: Arc<std::sync::atomic::AtomicBool>,
}

/// The timelines open in the window, by session name.
#[derive(Default)]
pub struct Timelines {
    open: Mutex<HashMap<String, Open>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Timelines {
    /// Open `session` and start indexing it on a thread. `on_appended` gets the new total
    /// whenever rows were added after the first pass. Opening an open session starts it over.
    pub fn open(
        &self,
        home: &std::path::Path,
        session: &str,
        on_appended: impl Fn(usize) + Send + 'static,
    ) -> Result<Opened, TimelineError> {
        let dir = session_dir::open(home, session)
            .map_err(|_| TimelineError { kind: "not_found" })?
            .path;
        let timeline = Timeline::open(&dir).map_err(|_| TimelineError { kind: "unreadable" })?;
        let timeline = Arc::new(Mutex::new(timeline));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.close(session);
        lock(&self.open).insert(
            session.to_owned(),
            Open {
                timeline: timeline.clone(),
                stop: stop.clone(),
            },
        );
        spawn_indexer(timeline.clone(), stop, on_appended);
        let t = lock(&timeline);
        Ok(Opened {
            total: t.total(),
            connections: t.connections(),
            indexing: true,
        })
    }

    pub fn page(
        &self,
        session: &str,
        filter: &Filter,
        offset: usize,
        limit: usize,
    ) -> Result<Page, TimelineError> {
        let timeline = lock(&self.open)
            .get(session)
            .map(|o| o.timeline.clone())
            .ok_or(TimelineError { kind: "not_open" })?;
        let page = lock(&timeline).page(filter, offset, limit.min(PAGE_ROWS));
        Ok(page)
    }

    pub fn close(&self, session: &str) {
        if let Some(open) = lock(&self.open).remove(session) {
            open.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// Index until caught up, then look again every `REFRESH_MS`. Each step holds the lock for a
/// bounded number of lines only, so `page` is never kept waiting for the whole file.
fn spawn_indexer(
    timeline: Arc<Mutex<Timeline>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    on_appended: impl Fn(usize) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("timeline-index".into())
        .spawn(move || {
            let mut announced = 0;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let used = {
                    let mut t = lock(&timeline);
                    let _ = t.refresh_files();
                    t.step(STEP_LINES)
                };
                if used > 0 {
                    continue;
                }
                let total = lock(&timeline).total();
                if total != announced {
                    announced = total;
                    on_appended(total);
                }
                std::thread::sleep(Duration::from_millis(REFRESH_MS));
            }
        });
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageRequest {
    pub offset: usize,
    pub limit: usize,
    #[serde(flatten)]
    pub filter: Filter,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: PAGE_ROWS,
            filter: Filter::default(),
        }
    }
}

mod commands {
    use super::*;
    use tauri::{AppHandle, Emitter, State};

    fn home() -> Result<std::path::PathBuf, TimelineError> {
        serux_store::home::serux_home().map_err(|_| TimelineError { kind: "unreadable" })
    }

    #[tauri::command]
    pub fn timeline_open(
        session_name: String,
        app: AppHandle,
        timelines: State<'_, Timelines>,
    ) -> Result<Opened, TimelineError> {
        let name = session_name.clone();
        timelines.open(&home()?, &session_name, move |total| {
            let _ = app.emit(
                "timeline-appended",
                serde_json::json!({ "sessionName": name, "total": total }),
            );
        })
    }

    #[tauri::command]
    pub fn timeline_page(
        session_name: String,
        request: Option<PageRequest>,
        timelines: State<'_, Timelines>,
    ) -> Result<Page, TimelineError> {
        let r = request.unwrap_or_default();
        timelines.page(&session_name, &r.filter, r.offset, r.limit)
    }

    #[tauri::command]
    pub fn timeline_close(session_name: String, timelines: State<'_, Timelines>) {
        timelines.close(&session_name);
    }
}

pub use commands::*;

#[cfg(test)]
#[path = "timeline_commands_tests.rs"]
mod tests;
