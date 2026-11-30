//! Rules in the settings window (T143, DESIGN.md 4.8.3, 4.13.3, F-PERM-07).
//!
//! The window lists the rules of the user, device and session layers and can
//! delete them. It cannot add one: rules come from "don't ask again" on a card.
//! The built-in layer is a table in the program, so it is counted and never
//! listed or deleted. A deletion writes `rule.changed` first; a rule whose
//! audit event cannot be written stays (RL-10).

use std::path::Path;

use serde::Serialize;
use serux_policy::{table_entry_count, Rule};
use serux_store::rules::{rule_changed_payload, RuleOp, StoredRule};
use serux_types::event::{Actor, EventType};
use serux_types::ids::DeviceId;
use serux_types::permission::{RuleDecision, RuleLayer};
use time::OffsetDateTime;

use crate::audit_queue::{AuditEntry, AuditQueue, AuditSink, NO_DEVICE};
use crate::catalog::CatalogState;
use crate::conversation_sink::ConversationFiles;

#[cfg(test)]
#[path = "rules_commands_tests.rs"]
mod tests;

/// Where the rules are kept. `files` are the files of every open conversation:
/// each keeps its own session rules (ADR-0062 B16).
pub struct Stores<'a> {
    pub home: &'a Path,
    pub catalog: &'a CatalogState,
    pub files: Vec<&'a ConversationFiles>,
    pub queue: &'a AuditQueue,
}

/// One rule as the window shows it. camelCase on the wire.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RuleRow {
    pub id: String,
    /// `user`, `device` or `session`.
    pub layer: &'static str,
    /// `allow`, `ask` or `deny`.
    pub decision: &'static str,
    pub console: Option<String>,
    pub pattern: String,
    pub note: Option<String>,
    /// The device a device rule belongs to, and its name.
    pub device: Option<String>,
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RulesView {
    pub rows: Vec<RuleRow>,
    /// How many entries the built-in table has. Counted, not listed.
    pub builtin: usize,
    /// Why `rules.toml` was not used, when it was not.
    pub problem: Option<String>,
}

/// Why a rule was not removed. The window turns the kind into words.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleError {
    /// Only the user, device and session layers can be deleted from.
    NotRemovable,
    NotFound,
    /// The audit event could not be written, so nothing was changed.
    Audit,
    /// The rule could not be taken out of its file.
    Store,
}

fn decision_word(d: RuleDecision) -> &'static str {
    match d {
        RuleDecision::Allow => "allow",
        RuleDecision::Ask => "ask",
        RuleDecision::Deny => "deny",
    }
}

fn row_of(rule: &StoredRule, layer: &'static str) -> RuleRow {
    RuleRow {
        id: rule.id.clone(),
        layer,
        decision: decision_word(rule.decision),
        console: rule.console.clone(),
        pattern: rule.pattern.clone(),
        note: rule.note.clone().filter(|n| !n.is_empty()),
        device: None,
        device_name: None,
    }
}

fn stored_of(rule: &Rule) -> StoredRule {
    StoredRule {
        id: rule.id.clone(),
        decision: rule.decision,
        console: rule.console.clone(),
        pattern: rule.pattern.clone(),
        note: (!rule.note.is_empty()).then(|| rule.note.clone()),
    }
}

/// The session rules of every open conversation, one per id: the first
/// conversation that has an id gives its row (ADR-0062 B16).
fn session_rules(s: &Stores<'_>) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    for rule in s.files.iter().flat_map(|f| f.session_rules()) {
        if rules.iter().all(|r| r.id != rule.id) {
            rules.push(rule);
        }
    }
    rules
}

/// Every rule a person can delete, by layer: user, then device, then session.
pub fn list(s: &Stores<'_>) -> RulesView {
    let (user, problem) = match serux_store::rules::load(s.home) {
        Ok(loaded) => (loaded.rules, loaded.problem),
        Err(e) => (Vec::new(), Some(e.to_string())),
    };
    let mut rows: Vec<RuleRow> = user.iter().map(|r| row_of(r, "user")).collect();
    for device in s.catalog.catalog().devices {
        let Ok(full) = s.catalog.device(&device.id) else {
            continue;
        };
        for rule in &full.rules {
            let mut row = row_of(rule, "device");
            row.device = Some(device.id.clone());
            row.device_name = Some(device.name.clone());
            rows.push(row);
        }
    }
    rows.extend(
        session_rules(s)
            .iter()
            .map(|r| row_of(&stored_of(r), "session")),
    );
    RulesView {
        rows,
        builtin: table_entry_count(),
        problem,
    }
}

/// The rule to delete and the device its audit event belongs to.
fn find(
    s: &Stores<'_>,
    layer: RuleLayer,
    device: Option<&str>,
    id: &str,
) -> Result<(StoredRule, String), RuleError> {
    let found = match layer {
        RuleLayer::User => serux_store::rules::load(s.home)
            .ok()
            .and_then(|l| l.rules.into_iter().find(|r| r.id == id))
            .map(|r| (r, NO_DEVICE.to_owned())),
        RuleLayer::Device => {
            let device = device.ok_or(RuleError::NotFound)?;
            s.catalog
                .device(device)
                .ok()
                .and_then(|d| d.rules.into_iter().find(|r| r.id == id))
                .map(|r| (r, device.to_owned()))
        }
        _ => session_rules(s)
            .iter()
            .find(|r| r.id == id)
            .map(|r| (stored_of(r), NO_DEVICE.to_owned())),
    };
    found.ok_or(RuleError::NotFound)
}

/// Every open conversation that has the id loses it (B16). Not `any`: that
/// would stop at the first one.
fn remove_session_rule(s: &Stores<'_>, id: &str) -> bool {
    let mut gone = false;
    for files in &s.files {
        gone |= files.remove_session_rule(id);
    }
    gone
}

fn take_out(s: &Stores<'_>, layer: RuleLayer, device: &str, id: &str) -> Result<(), RuleError> {
    let gone = match layer {
        RuleLayer::User => serux_store::rules::remove(s.home, id).map_err(|_| RuleError::Store)?,
        RuleLayer::Device => {
            let device = DeviceId::new(device).map_err(|_| RuleError::NotFound)?;
            s.catalog
                .remove_device_rule(&device, id)
                .map_err(|_| RuleError::Store)?
        }
        _ => remove_session_rule(s, id),
    };
    if gone {
        Ok(())
    } else {
        Err(RuleError::NotFound)
    }
}

/// Delete one rule: audit first, then the change. `sink` is where the audit
/// event goes; with no open session it is queued (RL-10).
pub fn remove(
    s: &Stores<'_>,
    sink: &dyn AuditSink,
    layer: &str,
    device: Option<&str>,
    id: &str,
) -> Result<RulesView, RuleError> {
    let layer = match layer {
        "user" => RuleLayer::User,
        "device" => RuleLayer::Device,
        "session" => RuleLayer::Session,
        _ => return Err(RuleError::NotRemovable),
    };
    let (rule, audit_device) = find(s, layer, device, id)?;
    let entry = AuditEntry {
        ts: OffsetDateTime::now_utc(),
        event_type: EventType::RuleChanged,
        actor: Actor::User,
        payload: rule_changed_payload(RuleOp::Remove, layer, &rule),
    };
    s.queue
        .record_change(sink, &audit_device, entry)
        .map_err(|_| RuleError::Audit)?;
    take_out(s, layer, &audit_device, id)?;
    Ok(list(s))
}

// ---- commands --------------------------------------------------------------

mod commands {
    use std::sync::Arc;

    use tauri::State;

    use super::{list, remove, RuleError, RulesView, Stores};
    use crate::ai_commands::AiState;
    use crate::audit_queue::AuditQueue;
    use crate::catalog::CatalogState;
    use crate::device_session::DeviceSessions;

    fn home() -> Result<std::path::PathBuf, RuleError> {
        serux_store::home::serux_home().map_err(|_| RuleError::Store)
    }

    /// The rules of the user, device and session layers. The session rows are
    /// those of every open conversation.
    #[tauri::command]
    pub fn rules_list(
        catalog: State<'_, CatalogState>,
        ai: State<'_, AiState>,
        queue: State<'_, AuditQueue>,
    ) -> Result<RulesView, RuleError> {
        let home = home()?;
        let tabs = ai.tabs();
        Ok(list(&Stores {
            home: &home,
            catalog: &catalog,
            files: tabs.iter().map(|t| t.files()).collect(),
            queue: &queue,
        }))
    }

    /// Delete a rule of the user, device or session layer (F-PERM-07). A
    /// session rule goes from every open conversation that has its id.
    #[tauri::command]
    pub fn rules_remove(
        layer: String,
        device: Option<String>,
        id: String,
        catalog: State<'_, CatalogState>,
        ai: State<'_, AiState>,
        queue: State<'_, AuditQueue>,
        sessions: State<'_, Arc<DeviceSessions>>,
    ) -> Result<RulesView, RuleError> {
        let home = home()?;
        let tabs = ai.tabs();
        let stores = Stores {
            home: &home,
            catalog: &catalog,
            files: tabs.iter().map(|t| t.files()).collect(),
            queue: &queue,
        };
        remove(&stores, &**sessions, &layer, device.as_deref(), &id)
    }
}

pub use commands::*;
