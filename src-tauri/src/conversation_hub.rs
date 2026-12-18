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

/// Stable in-memory handle for one chat within a tab group (DESIGN.md §3.6.2,
/// ADR-0031). Assigned by the hub when a chat opens; not persisted across
/// restarts.
pub type ChatHandle = u32;

/// Maximum number of open chats per terminal tab (DESIGN.md §3.6.2).
pub const MAX_OPEN_CHATS: usize = 5;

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
    /// The general conversation does not support multiple chats.
    GeneralChatOnly,
    /// The tab already has MAX_OPEN_CHATS chats open.
    TabFull,
}

/// The app's environment seen by one tab's conversation: its own files, the
/// connection it is bound to, everything else from the base. Unlike the inline
/// chat's env it keeps the terminals, SSH connections and login source.
struct TabEnv {
    base: Arc<dyn Env>,
    files: Arc<ConversationFiles>,
    key: String,
    /// The tabs the person linked with `@` (ADR-0069). Only memory: a resumed
    /// conversation starts with none, and a closed tab leaves the set.
    linked: Arc<Mutex<Vec<String>>>,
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
    fn linked_connections(&self) -> Vec<String> {
        self.linked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
    /// Stable in-memory handle, unique within the tab group of one key.
    pub(crate) handle: ChatHandle,
    pub(crate) env: Arc<dyn Env>,
    pub(crate) conversation: Conversation,
    pub(crate) outbound: Arc<AppOutbound>,
    /// The files of a keyed tab, so the history's delete guard can see them.
    /// `None` for the general conversation (the base env owns those).
    files: Option<Arc<ConversationFiles>>,
    /// The device of the bound connection, read when the tab was made.
    /// `None` for the general conversation.
    device: Option<String>,
    /// The connections linked with `@` (ADR-0069); shared with the tab's env.
    /// `None` for the general conversation.
    linked: Option<Arc<Mutex<Vec<String>>>>,
}

/// The most connections the person may link to one conversation, besides the
/// bound one (DESIGN.md 3.6, ADR-0069 Q2).
pub const MAX_LINKED: usize = 4;

/// Why a link or unlink was not done. The set is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkError {
    /// The conversation does not exist, or is the general one.
    NoSuchChat,
    /// Not an open serial or SSH connection, or the conversation's own.
    NotLinkable,
    /// Already `MAX_LINKED` linked.
    Full,
    /// The audit event could not be written.
    Failed,
}

impl Tab {
    pub(crate) fn files(&self) -> &ConversationFiles {
        self.env.conversation()
    }

    pub(crate) fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// Forget every link: a new or resumed conversation starts with none.
    pub(crate) fn clear_links(&self) {
        if let Some(set) = &self.linked {
            set.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
    }
}

/// A group of chats under one connection key (DESIGN.md §3.6.2).
/// The open chats of one tab (see `ConversationHub::chats_of`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OpenChats {
    pub handles: Vec<ChatHandle>,
    pub current: ChatHandle,
}

struct TabGroup {
    /// Open chats, each with a stable handle.
    chats: Vec<Arc<Tab>>,
    /// The handle the window last interacted with; commands without an explicit
    /// chat parameter target this one.
    current: ChatHandle,
    /// Counter for the next handle to assign.
    next_handle: ChatHandle,
    /// The device of the bound connection (cached from the first chat).
    device: String,
}

impl TabGroup {
    fn new(first: Arc<Tab>, device: String) -> Self {
        let handle = first.handle;
        Self {
            chats: vec![first],
            current: handle,
            next_handle: handle + 1,
            device,
        }
    }

    /// The chat the window is showing (commands without a handle target this).
    fn current_tab(&self) -> &Arc<Tab> {
        self.chats
            .iter()
            .find(|t| t.handle == self.current)
            .unwrap_or_else(|| self.chats.first().expect("group never empty"))
    }

    /// Find a chat by handle.
    fn by_handle(&self, handle: ChatHandle) -> Option<&Arc<Tab>> {
        self.chats.iter().find(|t| t.handle == handle)
    }

    fn is_full(&self) -> bool {
        self.chats.len() >= MAX_OPEN_CHATS
    }
}

#[derive(Default)]
struct Tabs {
    groups: HashMap<String, TabGroup>,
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
            handle: 0,
            env: base.clone(),
            conversation,
            outbound,
            files: None,
            device: None,
            linked: None,
        });
        let tabs = Tabs {
            groups: HashMap::new(),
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

    /// The current chat of `key` if it is open. Does not check the key again:
    /// a tab whose connection died can still be stopped and closed.
    pub(crate) fn get(&self, key: &Key) -> Option<Arc<Tab>> {
        match key {
            None => Some(self.general.clone()),
            Some(k) => {
                let tabs = self.lock();
                tabs.groups.get(k).map(|g| g.current_tab().clone())
            }
        }
    }

    /// A specific chat in the tab of `key`, by handle.
    pub(crate) fn get_chat(&self, key: &Key, handle: ChatHandle) -> Option<Arc<Tab>> {
        match key {
            None => {
                if handle == 0 {
                    Some(self.general.clone())
                } else {
                    None
                }
            }
            Some(k) => {
                let tabs = self.lock();
                tabs.groups
                    .get(k)
                    .and_then(|g| g.by_handle(handle).cloned())
            }
        }
    }

    /// The current chat of `key`, making the group if it is new. A new `Some`
    /// key must be the id of an open serial or SSH connection.
    pub(crate) fn ensure(&self, key: &Key) -> Result<Arc<Tab>, KeyError> {
        let Some(k) = key else {
            self.touch(key);
            return Ok(self.general.clone());
        };
        let mut tabs = self.lock();
        let tab = match tabs.groups.get(k) {
            Some(group) => group.current_tab().clone(),
            None => {
                let device = self.check_key(k)?;
                let tab = self.make_tab(k, device.clone(), 0);
                self.base.modes().bind(k, &device);
                tabs.groups
                    .insert(k.clone(), TabGroup::new(tab.clone(), device));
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

    /// A new tab bound to `key` with the given `handle`. Its cards carry the
    /// key (B7) and the shared mode book counts it as an open tab of `device`
    /// (B15). Only the first tab per key calls `bind`; additional chats share
    /// the binding.
    fn make_tab(&self, key: &str, device: String, handle: ChatHandle) -> Arc<Tab> {
        let home = self.base.home().to_path_buf();
        let modes = self.base.conversation().modes_arc();
        let files = Arc::new(ConversationFiles::with_modes(home, modes));
        let linked = Arc::new(Mutex::new(Vec::new()));
        let env: Arc<dyn Env> = Arc::new(TabEnv {
            base: self.base.clone(),
            files: files.clone(),
            key: key.to_owned(),
            linked: linked.clone(),
        });
        let desk = self.general.outbound.approvals();
        let approvals = Arc::new(ScopedApprovals::new(desk, key.to_owned(), handle));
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
        Arc::new(Tab {
            handle,
            env,
            conversation,
            outbound,
            files: Some(files),
            device: Some(device),
            linked: Some(linked),
        })
    }

    /// Link `connection` to the chat `handle` of `key` (ADR-0069). The audit
    /// event is written first; if it cannot be, nothing changes (RL-10). With no
    /// conversation open yet there is no log to write to, and the link is only
    /// memory: every action on it still names the device and `linked`.
    pub(crate) fn link(
        &self,
        key: &str,
        handle: ChatHandle,
        connection: &str,
    ) -> Result<(), LinkError> {
        let tab = self
            .get_chat(&Some(key.to_owned()), handle)
            .ok_or(LinkError::NoSuchChat)?;
        let set = tab.linked.clone().ok_or(LinkError::NoSuchChat)?;
        let device = self
            .check_key(connection)
            .map_err(|_| LinkError::NotLinkable)?;
        let current = set.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if connection == key || current.iter().any(|c| c == connection) {
            return Err(LinkError::NotLinkable);
        }
        if current.len() >= MAX_LINKED {
            return Err(LinkError::Full);
        }
        self.audit_link(&tab, EventType::ConversationLinked, connection, &device)?;
        set.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(connection.to_owned());
        Ok(())
    }

    /// Unlink `connection`. History stays; no new action can use it (Q5).
    pub(crate) fn unlink(
        &self,
        key: &str,
        handle: ChatHandle,
        connection: &str,
    ) -> Result<(), LinkError> {
        let tab = self
            .get_chat(&Some(key.to_owned()), handle)
            .ok_or(LinkError::NoSuchChat)?;
        let set = tab.linked.clone().ok_or(LinkError::NoSuchChat)?;
        let linked = set
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|c| c == connection);
        if !linked {
            return Ok(());
        }
        let device = self
            .base
            .sessions()
            .models()
            .device_of(connection)
            .unwrap_or_default();
        self.audit_link(&tab, EventType::ConversationUnlinked, connection, &device)?;
        set.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|c| c != connection);
        Ok(())
    }

    /// Drop `connection` from every conversation's linked set: its tab closed.
    pub(crate) fn drop_link_everywhere(&self, connection: &str) {
        for tab in self.all() {
            let Some(set) = &tab.linked else { continue };
            let had = set
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .any(|c| c == connection);
            if had {
                // Its running actions end as a stop does, before the link goes.
                let conv = tab.files().active_id();
                let report = self
                    .base
                    .sessions()
                    .actions()
                    .stop_connection(conv.as_deref(), connection);
                let sessions = self.base.sessions();
                crate::ai_stop::finish(&report, false, conv.as_deref(), &|device, entry| {
                    let _ = sessions.append_event(device, entry);
                });
                let _ = self.audit_link(&tab, EventType::ConversationUnlinked, connection, "");
                set.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .retain(|c| c != connection);
            }
        }
    }

    /// The connections linked to a chat, for the window and `<serux_context>`.
    pub(crate) fn linked_of(&self, key: &str, handle: ChatHandle) -> Vec<String> {
        self.get_chat(&Some(key.to_owned()), handle)
            .and_then(|t| t.linked.clone())
            .map(|s| s.lock().unwrap_or_else(PoisonError::into_inner).clone())
            .unwrap_or_default()
    }

    fn audit_link(
        &self,
        tab: &Tab,
        event_type: EventType,
        connection: &str,
        device: &str,
    ) -> Result<(), LinkError> {
        let Some(id) = tab.files().active_id() else {
            return Ok(());
        };
        let entry = AuditEntry {
            ts: time::OffsetDateTime::now_utc(),
            event_type,
            actor: serux_types::event::Actor::User,
            payload: serde_json::json!({
                "conversation_id": id,
                "linked_connection": connection,
                "linked_device": device,
            }),
        };
        AuditSink::append(tab.files(), crate::audit_queue::NO_DEVICE, entry)
            .map_err(|_| LinkError::Failed)
    }

    /// Mark `key` the most recently used tab.
    pub(crate) fn touch(&self, key: &Key) {
        mark_recent(&mut self.lock().recent, key);
    }

    // -- Multi-chat (T173, DESIGN.md §3.6.2) --------------------------------

    /// Open a new chat in the tab of `key`. The tab group must already exist
    /// (the connection must have been attached before). Returns the new chat's
    /// handle, or an error when the group is full or the key is None (the
    /// general conversation has only one chat).
    pub(crate) fn open_chat(&self, key: &Key) -> Result<ChatHandle, KeyError> {
        let Some(k) = key else {
            return Err(KeyError::GeneralChatOnly);
        };
        let mut tabs = self.lock();
        let group = tabs.groups.get_mut(k).ok_or(KeyError::UnknownConnection)?;
        if group.is_full() {
            return Err(KeyError::TabFull);
        }
        let handle = group.next_handle;
        group.next_handle += 1;
        let device = group.device.clone();
        // Release the lock before make_tab (which does no locking itself, but
        // the doc says not to hold the map while touching a tab).
        drop(tabs);
        let tab = self.make_tab(k, device, handle);
        let mut tabs = self.lock();
        if let Some(group) = tabs.groups.get_mut(k) {
            group.chats.push(tab);
            group.current = handle;
        }
        Ok(handle)
    }

    /// The chats the backend holds for `key`, in order, and the current one. A
    /// reloaded window has lost its own list; it asks for this one so a chat that
    /// holds a conversation is never left without a tab. `None` for the general
    /// conversation and for a key that was never opened.
    pub(crate) fn chats_of(&self, key: &Key) -> Option<OpenChats> {
        let k = key.as_ref()?;
        let tabs = self.lock();
        let group = tabs.groups.get(k)?;
        Some(OpenChats {
            handles: group.chats.iter().map(|t| t.handle).collect(),
            current: group.current_tab().handle,
        })
    }

    /// The handle of the default (first) chat of `key`.
    pub(crate) fn default_chat_handle(&self, key: &Key) -> Option<ChatHandle> {
        match key {
            None => Some(0),
            Some(k) => {
                let tabs = self.lock();
                tabs.groups
                    .get(k)
                    .and_then(|g| g.chats.first().map(|t| t.handle))
            }
        }
    }

    /// Set the current chat of a tab group. Used by the window when the
    /// person switches pages (T175).
    pub(crate) fn set_current_chat(&self, key: &Key, handle: ChatHandle) {
        if let Some(k) = key {
            let mut tabs = self.lock();
            if let Some(group) = tabs.groups.get_mut(k) {
                if group.by_handle(handle).is_some() {
                    group.current = handle;
                }
            }
        }
    }

    /// Close one chat of a tab: stop it, release its files, drop it from the
    /// group. The record stays in the history. The last chat of a tab is never
    /// removed (the window clears it instead), and an unknown handle is ignored.
    /// When the closed chat was the current one, a neighbour becomes current.
    pub(crate) fn close_chat(&self, key: &Key, handle: ChatHandle) {
        let Some(k) = key else { return };
        let removed = {
            let mut tabs = self.lock();
            let Some(group) = tabs.groups.get_mut(k) else {
                return;
            };
            let Some(at) = group.chats.iter().position(|t| t.handle == handle) else {
                return;
            };
            if group.chats.len() == 1 {
                return;
            }
            let tab = group.chats.remove(at);
            if group.current == handle {
                let near = at.min(group.chats.len() - 1);
                group.current = group.chats[near].handle;
            }
            tab
        };
        self.stop_tab(&removed, false);
        removed.files().release();
    }

    /// Stop one specific chat by handle.
    pub(crate) fn stop_chat(
        &self,
        key: &Key,
        handle: ChatHandle,
        interrupt: bool,
    ) -> Vec<StopItem> {
        match self.get_chat(key, handle) {
            Some(tab) => self.stop_tab(&tab, interrupt),
            None => Vec::new(),
        }
    }

    /// The phase of a specific chat by handle.
    pub(crate) fn phase_of_chat(&self, key: &Key, handle: ChatHandle) -> Option<Phase> {
        self.get_chat(key, handle)
            .map(|tab| tab.conversation.snapshot().phase)
    }

    /// The active conversation id of a specific chat.
    pub(crate) fn active_id_for_chat(&self, key: &Key, handle: ChatHandle) -> Option<String> {
        self.get_chat(key, handle)?.files().active_id()
    }

    /// Register the window's channel on this tab only; the snapshot is the
    /// tab's conversation as it stands.
    pub fn attach(&self, key: &Key, sink: Box<dyn EventSink>) -> Result<Snapshot, KeyError> {
        Ok(self.ensure(key)?.conversation.attach(sink))
    }

    /// Register the window's channel on one chat of the tab, by handle: a window
    /// that shows a chat other than the tab's current one must hear that chat's
    /// events and start from its snapshot. `UnknownConnection` when the chat is
    /// not open.
    pub fn attach_chat(
        &self,
        key: &Key,
        handle: ChatHandle,
        sink: Box<dyn EventSink>,
    ) -> Result<Snapshot, KeyError> {
        self.ensure(key)?;
        let tab = self
            .get_chat(key, handle)
            .ok_or(KeyError::UnknownConnection)?;
        Ok(tab.conversation.attach(sink))
    }

    /// The window is gone: take the channel off whichever tab holds it.
    pub fn detach(&self, channel_id: u32) {
        for tab in self.all() {
            tab.conversation.detach(channel_id);
        }
    }

    /// Every open chat, the general one first. The map is not held afterwards.
    pub(crate) fn all(&self) -> Vec<Arc<Tab>> {
        let mut out = vec![self.general.clone()];
        for group in self.lock().groups.values() {
            out.extend(group.chats.iter().cloned());
        }
        out
    }

    pub fn open_keys(&self) -> Vec<Key> {
        let mut keys: Vec<Key> = self.lock().groups.keys().map(|k| Some(k.clone())).collect();
        keys.sort();
        keys.insert(0, None);
        keys
    }

    /// Every open chat bound to `device`: who hears of a mode change of the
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
            .groups
            .iter()
            .filter(|(_, g)| g.device == device)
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
        // A resumed conversation starts with no links: connection ids change on
        // reconnect, so the person links again with `@` (ADR-0069 Q6).
        tab.clear_links();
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

    /// End all conversations of a tab: stop them, release files, drop the
    /// group. The records stay in history. Idempotent; the general conversation
    /// is never closed.
    pub fn close(&self, key: &Key) {
        let Some(k) = key else { return };
        let group = {
            let mut tabs = self.lock();
            tabs.recent.retain(|r| r != key);
            let group = tabs.groups.remove(k);
            if group.is_some() {
                self.base.modes().unbind(k);
            }
            group
        };
        if let Some(group) = group {
            for tab in &group.chats {
                self.stop_tab(tab, false);
                tab.files().release();
            }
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
            if let Some(group) = self.lock().groups.get(connection) {
                return group.current_tab().clone();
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
        // Other conversations lose their link to it first (ADR-0069 L8).
        self.drop_link_everywhere(connection);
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
