//! Application update check and background download (DESIGN.md 4.18.3, ADR-0073,
//! RL-13, RL-24).
//!
//! Only the decisions live here: whether a check may run, whether a found version
//! is offered, whether a download address is allowed, and the one-line local log.
//! The HTTP work is done by `tauri-plugin-updater`, called only after these pass.
//! Every failure is silent toward the window: it gets `None`, never an error text.
//! The download runs in the background; a verified package is installed when the
//! app exits, or at once when the person chooses Restart now.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use serux_network::{check, Mode, Purpose, Target, Verdict, UPDATE_HOST};

use crate::egress::mode_in;

/// Timeout of the manifest request (ADR-0073 D7).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// File under `<SERUX_HOME>` that receives one line per check or download.
pub const LOG_FILE: &str = "update.log";

/// Why a check ended without an offer. Written to the log as a word; no address,
/// no response text (ADR-0073 D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Offered,
    UpToDate,
    Skipped,
    Disabled,
    Refused,
    Failed,
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Outcome::Offered => "offered",
            Outcome::UpToDate => "up_to_date",
            Outcome::Skipped => "skipped",
            Outcome::Disabled => "disabled",
            Outcome::Refused => "refused",
            Outcome::Failed => "failed",
        }
    }
}

fn target(host: &str) -> Target {
    Target::new(host, 443, Purpose::Update)
}

/// The first check, before any request: the release host itself.
pub fn may_check(mode: Mode) -> bool {
    check(
        mode,
        &serux_network::update_whitelist(),
        &target(UPDATE_HOST),
    ) == Verdict::Allow
}

/// The second check, before a download: the host of the address the manifest named.
/// A host that is not on the fixed list is never downloaded from.
pub fn may_download(mode: Mode, host: &str) -> bool {
    check(mode, &serux_network::update_whitelist(), &target(host)) == Verdict::Allow
}

/// Whether a version the updater reported as newer is shown. The version comparison
/// itself is the plugin's: `check` returns only a release newer than the running one.
/// `manual` checks ignore the skipped version (ADR-0073 D4, D6).
pub fn offer_decision(found: &str, skipped: Option<&str>, manual: bool) -> Outcome {
    if found.trim().is_empty() {
        return Outcome::Failed;
    }
    if !manual
        && skipped.is_some_and(|s| s.trim_start_matches('v') == found.trim_start_matches('v'))
    {
        return Outcome::Skipped;
    }
    Outcome::Offered
}

// The manifest host checked before every request is `serux_network::UPDATE_HOST`; the
// endpoint itself is fixed in `tauri.conf.json` (`plugins.updater.endpoints`, DESIGN.md
// 4.18.3). The download host is read from the manifest and checked with `may_download`.

/// What the window is told about an offered version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub date: Option<String>,
    pub notes: Option<String>,
}

/// The answer to a manual check from the About dialog or the settings page (ADR-0073 D4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ManualCheck {
    Available { update: UpdateInfo },
    UpToDate,
    Failed,
}

/// Download progress sent while the package downloads in the background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// When the last check ran and whether it succeeded, for the settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LastCheck {
    pub ok: bool,
    /// Seconds since the Unix epoch.
    pub at: u64,
}

/// What the settings page shows about updates (DESIGN.md 4.18.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub skipped_version: Option<String>,
    pub last_check: Option<LastCheck>,
}

pub const PROGRESS_EVENT: &str = "update://progress";
pub const READY_EVENT: &str = "update://ready";
pub const FAILED_EVENT: &str = "update://failed";

/// What the backend keeps between the check, the download and the install.
#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<Update>>,
    /// Verified installer bytes of `pending`, once the background download ended.
    bytes: Mutex<Option<Vec<u8>>>,
    task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    checked: AtomicBool,
    last: Mutex<Option<LastCheck>>,
}

impl UpdateState {
    fn record(&self, outcome: Outcome) {
        if matches!(outcome, Outcome::Disabled) {
            return;
        }
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let ok = !matches!(outcome, Outcome::Failed | Outcome::Refused);
        if let Ok(mut last) = self.last.lock() {
            *last = Some(LastCheck { ok, at });
        }
    }

    fn set_pending(&self, update: Update) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = Some(update);
        }
    }

    fn clear(&self) {
        if let Ok(mut slot) = self.task.lock() {
            if let Some(task) = slot.take() {
                task.abort();
            }
        }
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
        if let Ok(mut bytes) = self.bytes.lock() {
            *bytes = None;
        }
    }
}

fn info_of(u: &Update) -> UpdateInfo {
    UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        date: u
            .date
            .map(|d| format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day())),
        notes: u.body.clone(),
    }
}

/// The one request the check makes, with the builder the caller prepared. `None` from the
/// plugin means no newer version. Every failure is the one word `Failed`.
pub async fn run_check(
    builder: tauri_plugin_updater::UpdaterBuilder,
) -> Result<Option<Update>, Outcome> {
    let updater = builder
        .timeout(CHECK_TIMEOUT)
        .no_proxy()
        .build()
        .map_err(|_| Outcome::Failed)?;
    updater.check().await.map_err(|_| Outcome::Failed)
}

/// The network check first, then the request.
async fn check_now(app: &tauri::AppHandle, home: &Path) -> Result<Option<Update>, Outcome> {
    if !may_check(mode_in(home)) {
        return Err(Outcome::Refused);
    }
    run_check(app.updater_builder()).await
}

/// Once per start, only when the switch is on. Any failure is silent (ADR-0073 D7).
#[tauri::command]
pub async fn update_check_startup(app: tauri::AppHandle) -> Option<UpdateInfo> {
    let state = app.state::<Arc<UpdateState>>();
    if state.checked.swap(true, Ordering::SeqCst) {
        return None;
    }
    let Ok(home) = serux_store::home::serux_home() else {
        return None;
    };
    let Ok(loaded) = serux_store::config::load(&home) else {
        return None;
    };
    if loaded.problem.is_some() || !loaded.config.updates.check_on_start {
        log_line(&home, Outcome::Disabled, None);
        return None;
    }
    let update = match check_now(&app, &home).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            state.record(Outcome::UpToDate);
            log_line(&home, Outcome::UpToDate, None);
            return None;
        }
        Err(outcome) => {
            state.record(outcome);
            log_line(&home, outcome, None);
            return None;
        }
    };
    let outcome = offer_decision(
        &update.version,
        loaded.config.updates.skipped_version.as_deref(),
        false,
    );
    state.record(outcome);
    log_line(&home, outcome, Some(&update.version));
    if outcome != Outcome::Offered {
        return None;
    }
    let info = info_of(&update);
    state.set_pending(update);
    Some(info)
}

/// A check the person asked for. It ignores the switch and the skipped version.
#[tauri::command]
pub async fn update_check_manual(app: tauri::AppHandle) -> ManualCheck {
    let state = app.state::<Arc<UpdateState>>();
    let Ok(home) = serux_store::home::serux_home() else {
        return ManualCheck::Failed;
    };
    let skipped = serux_store::config::load(&home)
        .ok()
        .and_then(|l| l.config.updates.skipped_version);
    let update = match check_now(&app, &home).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            state.record(Outcome::UpToDate);
            log_line(&home, Outcome::UpToDate, None);
            return ManualCheck::UpToDate;
        }
        Err(outcome) => {
            state.record(outcome);
            log_line(&home, outcome, None);
            return ManualCheck::Failed;
        }
    };
    let outcome = offer_decision(&update.version, skipped.as_deref(), true);
    state.record(outcome);
    log_line(&home, outcome, Some(&update.version));
    if outcome != Outcome::Offered {
        return ManualCheck::UpToDate;
    }
    let info = info_of(&update);
    state.set_pending(update);
    ManualCheck::Available { update: info }
}

/// Start downloading the offered version in the background. The download host is checked
/// first; the signature is verified by the plugin before the bytes are kept. Progress,
/// then `READY_EVENT` or `FAILED_EVENT`, reach the window by event.
#[tauri::command]
pub async fn update_download(app: tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<Arc<UpdateState>>();
    let Ok(home) = serux_store::home::serux_home() else {
        return Err("failed".to_owned());
    };
    let update = {
        let Ok(pending) = state.pending.lock() else {
            return Err("failed".to_owned());
        };
        pending.clone().ok_or_else(|| "no update".to_owned())?
    };
    let host = update.download_url.host_str().unwrap_or("").to_owned();
    if !may_download(mode_in(&home), &host) {
        log_line(&home, Outcome::Refused, Some(&update.version));
        return Err("refused".to_owned());
    }
    let Ok(mut slot) = state.task.lock() else {
        return Err("failed".to_owned());
    };
    if slot.is_some() {
        return Err("busy".to_owned());
    }
    let emitter = app.clone();
    let clear = app.clone();
    let log_home = home.clone();
    let version = update.version.clone();
    let info = info_of(&update);
    let task = tauri::async_runtime::spawn(async move {
        let mut downloaded = 0u64;
        let mut total = None;
        let result = update
            .download(
                |chunk, content_length| {
                    downloaded += chunk as u64;
                    total = content_length;
                    let _ = emitter.emit(PROGRESS_EVENT, Progress { downloaded, total });
                },
                || {},
            )
            .await;
        match result {
            Ok(bytes) => {
                if let Some(st) = clear.try_state::<Arc<UpdateState>>() {
                    if let Ok(mut kept) = st.bytes.lock() {
                        *kept = Some(bytes);
                    }
                }
                let _ = emitter.emit(READY_EVENT, info);
            }
            Err(_) => {
                log_line(&log_home, Outcome::Failed, Some(&version));
                let _ = emitter.emit(FAILED_EVENT, ());
            }
        }
        if let Some(st) = clear.try_state::<Arc<UpdateState>>() {
            if let Ok(mut slot) = st.task.lock() {
                *slot = None;
            }
        }
    });
    *slot = Some(task);
    Ok(())
}

/// Install the downloaded package now and restart. On Windows the plugin starts the NSIS
/// installer with `/R` and ends this process. An error leaves the update ready to try again.
#[tauri::command]
pub fn update_install(app: tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<Arc<UpdateState>>();
    let Some((update, bytes)) = take_ready(&state) else {
        return Err("no update".to_owned());
    };
    if update.install(bytes).is_err() {
        if let Ok(home) = serux_store::home::serux_home() {
            log_line(&home, Outcome::Failed, Some(&update.version));
        }
        return Err("failed".to_owned());
    }
    Ok(())
}

/// Install the downloaded package when the app exits, without restarting it. Called from
/// `RunEvent::Exit` after the sessions are closed (DESIGN.md 4.18.3). Nothing is installed
/// when no download finished.
pub fn install_on_exit(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<Arc<UpdateState>>() else {
        return;
    };
    let Some((update, bytes)) = take_ready(&state) else {
        return;
    };
    let version = update.version.clone();
    if update.restart_after_install(false).install(bytes).is_err() {
        if let Ok(home) = serux_store::home::serux_home() {
            log_line(&home, Outcome::Failed, Some(&version));
        }
    }
}

fn take_ready(state: &UpdateState) -> Option<(Update, Vec<u8>)> {
    let update = state.pending.lock().ok().and_then(|p| p.clone())?;
    let bytes = state.bytes.lock().ok().and_then(|mut b| b.take())?;
    Some((update, bytes))
}

/// Remember the version the person chose to skip (ADR-0073 D6). Only that one.
#[tauri::command]
pub fn update_skip(app: tauri::AppHandle, version: String) -> Result<(), String> {
    let state = app.state::<Arc<UpdateState>>();
    let home = serux_store::home::serux_home().map_err(|_| "failed".to_owned())?;
    let loaded = serux_store::config::load(&home).map_err(|_| "failed".to_owned())?;
    if loaded.problem.is_some() {
        return Err("failed".to_owned());
    }
    let mut config = loaded.config;
    config.updates.skipped_version = Some(version);
    serux_store::config::save(&home, &config).map_err(|_| "failed".to_owned())?;
    state.clear();
    Ok(())
}

/// Offer the skipped version again: clear `[updates] skipped_version` (settings page).
#[tauri::command]
pub fn update_clear_skip() -> Result<(), String> {
    let home = serux_store::home::serux_home().map_err(|_| "failed".to_owned())?;
    let loaded = serux_store::config::load(&home).map_err(|_| "failed".to_owned())?;
    if loaded.problem.is_some() {
        return Err("failed".to_owned());
    }
    let mut config = loaded.config;
    config.updates.skipped_version = None;
    serux_store::config::save(&home, &config).map_err(|_| "failed".to_owned())
}

/// The skipped version and the outcome of the last check, for the settings page.
#[tauri::command]
pub fn update_status(app: tauri::AppHandle) -> UpdateStatus {
    let skipped_version = serux_store::home::serux_home()
        .ok()
        .and_then(|h| serux_store::config::load(&h).ok())
        .filter(|l| l.problem.is_none())
        .and_then(|l| l.config.updates.skipped_version);
    let last_check = app
        .state::<Arc<UpdateState>>()
        .last
        .lock()
        .ok()
        .and_then(|l| *l);
    UpdateStatus {
        skipped_version,
        last_check,
    }
}

/// Append one line: seconds since the epoch, the outcome word, the version when known.
/// Best effort: a log that cannot be written is not an error the person needs.
pub fn log_line(home: &Path, outcome: Outcome, version: Option<&str>) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = match version {
        Some(v) => format!("{secs} {} {v}\n", outcome.word()),
        None => format!("{secs} {}\n", outcome.word()),
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join(LOG_FILE))
    {
        let _ = f.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_host_is_allowed_when_limited_and_refused_when_disabled() {
        assert!(may_check(Mode::Limited));
        assert!(!may_check(Mode::Disabled));
    }

    #[test]
    fn only_the_fixed_download_hosts_may_be_downloaded_from() {
        assert!(may_download(Mode::Limited, "objects.githubusercontent.com"));
        assert!(may_download(
            Mode::Limited,
            "release-assets.githubusercontent.com"
        ));
        assert!(!may_download(Mode::Limited, "evil.example.test"));
        assert!(!may_download(Mode::Disabled, "github.com"));
    }

    #[test]
    fn a_newer_version_that_was_not_skipped_is_offered() {
        assert_eq!(offer_decision("0.3.2", None, false), Outcome::Offered);
    }

    #[test]
    fn the_skipped_version_is_not_offered_but_a_higher_one_is() {
        assert_eq!(
            offer_decision("0.3.2", Some("0.3.2"), false),
            Outcome::Skipped
        );
        assert_eq!(
            offer_decision("v0.3.2", Some("0.3.2"), false),
            Outcome::Skipped
        );
        assert_eq!(
            offer_decision("0.3.3", Some("0.3.2"), false),
            Outcome::Offered
        );
    }

    #[test]
    fn a_manual_check_ignores_the_skipped_version() {
        assert_eq!(
            offer_decision("0.3.2", Some("0.3.2"), true),
            Outcome::Offered
        );
    }

    #[test]
    fn an_empty_version_fails_quietly() {
        assert_eq!(offer_decision("", None, false), Outcome::Failed);
    }

    #[test]
    fn the_log_gets_one_line_with_no_address() {
        let dir = std::env::temp_dir().join(format!("serux-update-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");

        log_line(&dir, Outcome::Failed, None);
        log_line(&dir, Outcome::Offered, Some("0.3.2"));

        let text = std::fs::read_to_string(dir.join(LOG_FILE)).expect("read");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" failed"), "{text}");
        assert!(lines[1].ends_with(" offered 0.3.2"), "{text}");
        assert!(!text.contains("http"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_check_keeps_only_a_failure_or_a_success() {
        let state = UpdateState::default();
        state.record(Outcome::Disabled);
        assert!(state.last.lock().expect("lock").is_none());

        state.record(Outcome::Failed);
        let last = state.last.lock().expect("lock").expect("recorded");
        assert!(!last.ok);
        assert!(last.at > 0);

        state.record(Outcome::Offered);
        assert!(state.last.lock().expect("lock").expect("recorded").ok);
    }
}
