//! One AI conversation per terminal tab (ADR-0062 B1 to B5, DESIGN.md 3.6,
//! 4.9.13). The hub holds the general conversation (key `None`, the one the
//! window had before) and one conversation for each open serial or SSH
//! connection, so several turns run at the same time.
//!
//! Lock order: the resume gate, then the hub's tab map. Take the map, clone
//! the `Arc<Tab>` you need, release it, and only then touch the tab (its files,
//! its conversation). Never call into a tab while the map is held, and never
//! take the map while holding a tab's lock. Under the map only leaf locks are
//! taken: the terminal models (`check_key`) and the mode book (`bind`,
//! `unbind`, so a tab's binding changes with its entry in the map). Under the
//! gate (not the map) `resume_then` lets the inline chat release its files;
//! nothing that holds the inline chat's locks takes the gate.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use serux_agent::ports::{EventSink, Providers};
use serux_agent::{Conversation, Phase, ResumeError, ResumeOutcome, Snapshot};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_types::event::EventType;
use serux_types::ids::ConnectionId;
use tokio::runtime::Handle;

use crate::ai_approval::ScopedApprovals;
use crate::ai_commands::{AppOutbound, Env, StopItem};
use crate::audit_queue::{AuditEntry, AuditError, AuditQueue, AuditSink};
use crate::catalog::CatalogState;
use crate::checkpoint_state::ActionObserver;
use crate::conversation_commands::{CommandError, ResumeRefusal};
use crate::conversation_sink::{AppSink, ConversationFiles};
use crate::device_session::DeviceSessions;

/// The tab a conversation belongs to: a connection id, or `None` for the
/// general conversation (no tab, welcome page, local shell).
pub type Key = Option<String>;

/// The owner key of the general conversation's attached files. A tab key is a
/// connection id and never empty, so the two cannot meet.
pub const GENERAL_OWNER: &str = "";

/// Why a key from the window was not accepted. Nothing was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyError {
    /// Not the id of an open serial or SSH connection (a local shell has no
    /// model, so its id is refused as well).
    UnknownConnection,
}

/// The app's environment seen by one tab's conversation: its own files, the
/// connection it is bound to, everything else from the base. Unlike the inline
/// chat's env it keeps the terminals, SSH connections and login source.
struct TabEnv {
    base: Arc<dyn Env>,
    files: Arc<ConversationFiles>,
    key: String,
}

impl Env for TabEnv {
    fn home(&self) -> &Path {
        self.base.home()
    }
    fn catalog(&self) -> &CatalogState {
        self.base.catalog()
    }
    fn audit_queue(&self) -> &AuditQueue {
        self.base.audit_queue()
    }
    fn sessions(&self) -> &DeviceSessions {
        self.base.sessions()
    }
    fn conversation(&self) -> &ConversationFiles {
        &self.files
    }
    fn modes(&self) -> &crate::mode_state::ModeBook {
        self.base.modes()
    }
    fn bound_connection(&self) -> Option<String> {
        Some(self.key.clone())
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        self.base.vault()
    }
    fn terminals(&self) -> Option<&crate::terminal::Sessions> {
        self.base.terminals()
    }
    fn ssh(&self) -> Option<&crate::ssh_commands::SshConnections> {
        self.base.ssh()
    }
    fn login_source(
        &self,
        device: &str,
        connection: &str,
        credential_ref: &str,
    ) -> Option<Box<dyn crate::serial_login::LoginSource>> {
        self.base.login_source(device, connection, credential_ref)
    }
    fn sudo_secret(
        &self,
        device: &str,
        connection: &str,
    ) -> Option<crate::sudo_secret::SudoSecret> {
        self.base.sudo_secret(device, connection)
    }
    fn dirty_wait(&self) -> std::time::Duration {
        self.base.dirty_wait()
    }
    fn skills(&self) -> Option<&serux_agent::skills::SkillScanner> {
        self.base.skills()
    }
    fn mirror(&self) -> Option<&crate::exec_mirror::MirrorFeed> {
        self.base.mirror()
    }
    #[cfg(test)]
    fn redactor_fault(&self) -> Option<serux_agent::redact::FaultSwitch> {
        self.base.redactor_fault()
    }
}

/// One conversation with what it writes to and sends through.
pub(crate) struct Tab {
    pub(crate) env: Arc<dyn Env>,
    pub(crate) conversation: Conversation,
    pub(crate) outbound: Arc<AppOutbound>,
    /// The files of a keyed tab, so the history's delete guard can see them.
    /// `None` for the general conversation (the base env owns those).
    files: Option<Arc<ConversationFiles>>,
    /// The device of the bound connection, read when the tab was made.
    /// `None` for the general conversation.
    device: Option<String>,
}

impl Tab {
    pub(crate) fn files(&self) -> &ConversationFiles {
        self.env.conversation()
    }

    pub(crate) fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }
}

#[derive(Default)]
struct Tabs {
    map: HashMap<String, Arc<Tab>>,
    /// Keys, most recently used first. The general conversation is always in it.
    recent: Vec<Key>,
}

pub struct ConversationHub {
    base: Arc<dyn Env>,
    handle: Handle,
    providers: Arc<dyn Providers>,
    general: Arc<Tab>,
    tabs: Mutex<Tabs>,
    /// Held from the check to the switch of a resume, so two tabs cannot both
    /// pass the check for one conversation. Taken before the tab map.
    resuming: Mutex<()>,
}

impl ConversationHub {
    /// The general conversation reuses `base.conversation()` and `outbound`.
    /// It has no device whatever it is handed (ADR-0062 B1, AC-190, RL-26):
    /// no device tools (each answers `no_device`), no device credentials, no
    /// `<serux_context>`; a reference card is still read from the device and
    /// connection it carries (B6).
    pub fn new(
        base: Arc<dyn Env>,
        handle: Handle,
        outbound: Arc<AppOutbound>,
        providers: Arc<dyn Providers>,
    ) -> Self {
        let sink = Arc::new(AppSink::new(base.clone()));
        let conversation =
            Conversation::without_device(handle.clone(), outbound.clone(), providers.clone(), sink);
        let general = Arc::new(Tab {
            env: base.clone(),
            conversation,
            outbound,
            files: None,
            device: None,
        });
        let tabs = Tabs {
            map: HashMap::new(),
            recent: vec![None],
        };
        Self {
            base,
            handle,
            providers,
            general,
            tabs: Mutex::new(tabs),
            resuming: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Tabs> {
        self.tabs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn sessions(&self) -> &DeviceSessions {
        self.base.sessions()
    }

    /// What a side question of `tab` is made of: the tab's own env (its
    /// conversation record and bound connection), an outbound that writes no
    /// chat line, the hub's providers and runtime handle (DESIGN.md 4.9.17 (f)).
    pub(crate) fn aside_parts(&self, tab: &Tab) -> crate::aside_chat::AsideParts {
        let outbound = tab.outbound.aside_copy();
        crate::aside_chat::AsideParts {
            env: tab.env.clone(),
            handle: self.handle.clone(),
            outbound: Arc::new(outbound),
            providers: self.providers.clone(),
            device: tab.device().map(str::to_owned),
        }
    }

    pub(crate) fn general(&self) -> &Arc<Tab> {
        &self.general
    }

    /// The tab of `key` if it is open. Does not check the key again: a tab
    /// whose connection died can still be stopped and closed.
    pub(crate) fn get(&self, key: &Key) -> Option<Arc<Tab>> {
        match key {
            None => Some(self.general.clone()),
            Some(k) => self.lock().map.get(k).cloned(),
        }
    }

    /// The tab of `key`, made if it is new. A new `Some` key must be the id of
    /// an open serial or SSH connection (the window's word is not trusted).
    pub(crate) fn ensure(&self, key: &Key) -> Result<Arc<Tab>, KeyError> {
        let Some(k) = key else {
            self.touch(key);
            return Ok(self.general.clone());
        };
        let mut tabs = self.lock();
        let tab = match tabs.map.get(k) {
            Some(tab) => tab.clone(),
            None => {
                let device = self.check_key(k)?;
                let tab = self.make_tab(k, device);
                tabs.map.insert(k.clone(), tab.clone());
                tab
            }
        };
        mark_recent(&mut tabs.recent, key);
        Ok(tab)
    }

    /// The device of the connection `key`, when it is an open one.
    fn check_key(&self, key: &str) -> Result<String, KeyError> {
        key.parse::<ConnectionId>()
            .map_err(|_| KeyError::UnknownConnection)?;
        self.base
            .sessions()
            .models()
            .device_of(key)
            .ok_or(KeyError::UnknownConnection)
    }

    /// A new tab bound to `key`. Its cards carry the key (B7) and the shared
    /// mode book counts it as an open tab of `device` (B15).
    fn make_tab(&self, key: &str, device: String) -> Arc<Tab> {
        let home = self.base.home().to_path_buf();
        let modes = self.base.conversation().modes_arc();
        let files = Arc::new(ConversationFiles::with_modes(home, modes));
        let env: Arc<dyn Env> = Arc::new(TabEnv {
            base: self.base.clone(),
            files: files.clone(),
            key: key.to_owned(),
        });
        let desk = self.general.outbound.approvals();
        let approvals = Arc::new(ScopedApprovals::new(desk, key.to_owned()));
        let outbound = Arc::new(
            AppOutbound::new(env.clone())
                .with_approvals(approvals)
                .with_registry(self.general.outbound.registry())
                .with_owner(key),
        );
        let sink = Arc::new(AppSink::new(env.clone()));
        let conversation = Conversation::new(
            self.handle.clone(),
            outbound.clone(),
            self.providers.clone(),
            sink,
        );
        self.base.modes().bind(key, &device);
        Arc::new(Tab {
            env,
            conversation,
            outbound,
            files: Some(files),
            device: Some(device),
        })
    }

    /// Mark `key` the most recently used tab.
    pub(crate) fn touch(&self, key: &Key) {
        mark_recent(&mut self.lock().recent, key);
    }

    /// Register the window's channel on this tab only; the snapshot is the
    /// tab's conversation as it stands.
    pub fn attach(&self, key: &Key, sink: Box<dyn EventSink>) -> Result<Snapshot, KeyError> {
        Ok(self.ensure(key)?.conversation.attach(sink))
    }

    /// The window is gone: take the channel off whichever tab holds it.
    pub fn detach(&self, channel_id: u32) {
        for tab in self.all() {
            tab.conversation.detach(channel_id);
        }
    }

    /// Every open tab, the general one first. The map is not held afterwards.
    pub(crate) fn all(&self) -> Vec<Arc<Tab>> {
        let mut out = vec![self.general.clone()];
        out.extend(self.lock().map.values().cloned());
        out
    }

    pub fn open_keys(&self) -> Vec<Key> {
        let mut keys: Vec<Key> = self.lock().map.keys().map(|k| Some(k.clone())).collect();
        keys.sort();
        keys.insert(0, None);
        keys
    }

    /// Every open tab bound to `device`: who hears of a mode change of the
    /// device (ADR-0062 B11). Not the general conversation: it has no device.
    pub(crate) fn mode_tabs(&self, device: &str) -> Vec<Arc<Tab>> {
        let mut tabs = self.all();
        tabs.retain(|t| t.device() == Some(device));
        tabs
    }

    /// The keys (connection ids) of the open tabs bound to `device`: whose open
    /// approval cards a mode switch of the device settles (T180).
    pub(crate) fn mode_keys(&self, device: &str) -> Vec<String> {
        self.lock()
            .map
            .iter()
            .filter(|(_, t)| t.device() == Some(device))
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Resume `id` into the tab of `key` (ADR-0062 B10), making the tab when
    /// the key is a new open connection. Refused when another tab or one of
    /// `elsewhere` (the inline chat) has `id` open: two writers would break the
    /// event chain of one directory. Blocking (disk, redactor).
    pub fn resume(
        &self,
        key: &Key,
        id: &str,
        endpoint_id: Option<&str>,
        elsewhere: &[&ConversationFiles],
    ) -> Result<ResumeOutcome, ResumeRefusal> {
        self.resume_then(key, id, endpoint_id, elsewhere, || {})
    }

    /// As `resume`, calling `release` once the checks passed and the tab is
    /// idle, just before the switch, all under the resume gate. The inline
    /// chat lets go of `id` there (B13), so no tab can take it in between;
    /// a refused move leaves the inline chat as it was.
    pub fn resume_then(
        &self,
        key: &Key,
        id: &str,
        endpoint_id: Option<&str>,
        elsewhere: &[&ConversationFiles],
        release: impl FnOnce(),
    ) -> Result<ResumeOutcome, ResumeRefusal> {
        let _gate = self.resuming.lock().unwrap_or_else(PoisonError::into_inner);
        let tab = self.ensure(key).map_err(ResumeRefusal::Key)?;
        let holds = |f: &ConversationFiles| f.active_id().as_deref() == Some(id);
        // The general conversation is the panel after a restart, not a place the person put
        // the conversation: a device tab may take it from an idle one, which starts over.
        let general_gives_way = key.is_some()
            && holds(self.general.files())
            && self.general.conversation.snapshot().phase == Phase::Idle;
        let in_a_tab = self.all().iter().any(|t| {
            let general = Arc::ptr_eq(t, &self.general) && general_gives_way;
            !Arc::ptr_eq(t, &tab) && !general && holds(t.files())
        });
        if in_a_tab || elsewhere.iter().any(|f| holds(f)) {
            return Err(ResumeRefusal::Files(CommandError::InUse));
        }
        if tab.conversation.snapshot().phase != Phase::Idle {
            return Err(ResumeRefusal::Resume(ResumeError::Busy));
        }
        release();
        let outcome = tab
            .conversation
            .resume(id, endpoint_id)
            .map_err(ResumeRefusal::Resume)?;
        // After the switch, so a resume that fails leaves the general conversation as it was.
        if general_gives_way {
            self.general.conversation.new_chat();
        }
        Ok(outcome)
    }

    /// The files of every keyed tab, for the history's delete guard.
    pub fn tab_files(&self) -> Vec<Arc<ConversationFiles>> {
        let tabs = self.all();
        tabs.iter().filter_map(|t| t.files.clone()).collect()
    }

    /// Stop one tab (RL-05, DESIGN.md 4.7.5). Nothing here waits on the model
    /// or on the loop. Only this tab's actions, connections and suggestions
    /// are touched. See `AiState::stop` for the order of the steps.
    pub(crate) fn stop_tab(&self, tab: &Tab, interrupt: bool) -> Vec<StopItem> {
        let sessions = self.base.sessions();
        let conv = tab.files().active_id();
        let report = sessions.actions().stop(conv.as_deref());
        if interrupt {
            if let Some(terminals) = self.base.terminals() {
                for connection in &report.running_connections {
                    let _ = terminals.takeover(connection, true);
                }
            }
        }
        tab.conversation.stop();
        tab.files().suggestions().abort_all();
        crate::ai_stop::finish(&report, interrupt, conv.as_deref(), &|device, entry| {
            let _ = sessions.append_event(device, entry);
        });
        report
            .list
            .iter()
            .map(|i| StopItem {
                group: i.group,
                command: i.command.clone(),
            })
            .collect()
    }

    /// Stop `key` and leave it alone otherwise. Empty when there is no such tab.
    pub fn stop(&self, key: &Key, interrupt: bool) -> Vec<StopItem> {
        match self.get(key) {
            Some(tab) => self.stop_tab(&tab, interrupt),
            None => Vec::new(),
        }
    }

    /// End the conversation of a tab: stop it, release its files, drop it. The
    /// record stays in the history. Idempotent; the general conversation is
    /// never closed.
    pub fn close(&self, key: &Key) {
        let Some(k) = key else { return };
        let tab = {
            let mut tabs = self.lock();
            tabs.recent.retain(|r| r != key);
            let tab = tabs.map.remove(k);
            if tab.is_some() {
                // The last tab of its device takes the device's mode with it
                // (B15). Under the map, so a new tab of the same key made in
                // the meantime keeps its own binding.
                self.base.modes().unbind(k);
            }
            tab
        };
        if let Some(tab) = tab {
            self.stop_tab(&tab, false);
            tab.files().release();
        }
    }

    /// The tab that owns an action event: by its `conversation_id`, else by
    /// its `connection`, else the general conversation.
    fn owner_of(&self, payload: &Value) -> Arc<Tab> {
        let tabs = self.all();
        if let Some(id) = payload["conversation_id"].as_str() {
            let own = |t: &&Arc<Tab>| t.files().active_id().as_deref() == Some(id);
            if let Some(tab) = tabs.iter().find(own) {
                return tab.clone();
            }
        }
        if let Some(connection) = payload["connection"].as_str() {
            if let Some(tab) = self.lock().map.get(connection) {
                return tab.clone();
            }
        }
        self.general.clone()
    }
}

fn mark_recent(recent: &mut Vec<Key>, key: &Key) {
    recent.retain(|r| r != key);
    recent.insert(0, key.clone());
}

impl ActionObserver for ConversationHub {
    fn before(&self, event_type: EventType, payload: &Value) {
        ActionObserver::before(self.owner_of(payload).files(), event_type, payload);
    }

    fn after(&self, event_type: EventType, payload: &Value) {
        ActionObserver::after(self.owner_of(payload).files(), event_type, payload);
    }

    fn connection_state(&self, device: &str) {
        // One mode book is shared by every tab: asking once is enough.
        ActionObserver::connection_state(self.general.files(), device);
    }

    fn connection_closed(&self, connection: &str) {
        self.close(&Some(connection.to_owned()));
    }
}

/// Device-setting events (ADR-0062 B18) go to the most recently used tab that
/// has a conversation open; with none open the caller queues them as before.
impl AuditSink for ConversationHub {
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError> {
        let order = self.lock().recent.clone();
        for key in order {
            let Some(tab) = self.get(&key) else { continue };
            match AuditSink::append(tab.files(), device, entry.clone()) {
                Err(AuditError::NoSession) => continue,
                done => return done,
            }
        }
        Err(AuditError::NoSession)
    }
}
