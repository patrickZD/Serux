//! T195, DESIGN.md 4.9.7, ADR-0074: Skill draft generation, save and export.
//! Only the model is scripted; the files, audit log, redactor and Skill
//! scanner are the real app pieces.
//!
//! A child of `ai_commands::tests`, so it reuses the rig.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use serux_llm::{Reply, StopReason, StreamEvent};
use serux_store::credential::{CredentialError, CredentialVault};
use time::macros::datetime;

use std::sync::Arc;

use super::{answer, private_endpoint, rig, Rig, TestEnv};
use crate::ai_commands::Env;
use crate::audit_queue::AuditQueue;
use crate::catalog::CatalogState;
use crate::conversation_sink::ConversationFiles;
use crate::device_session::DeviceSessions;
use crate::skill_commands::views;
use crate::skill_draft::{
    check_with, export_with, generate_in, ready_in, save_with, DraftReply, ExportedReply,
    SavedReply, SkillError,
};

const SECRET: &str = "sk-live-123456";
const NOW: time::OffsetDateTime = datetime!(2026-12-18 10:00:00 UTC);

const DRAFT: &str = "---\nname: uart-boot\ndescription: 串口启动失败的排查步骤。\nmetadata:\n  version: \"1.0.0\"\n---\n# 串口启动排查\n\n1. 发送 `help` 看输出。";

fn draft_reply(text: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta(text.to_owned())),
        Ok(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: None,
            refusal: None,
        }),
    ])
}

fn dir_file(r: &Rig, name: &str) -> Vec<u8> {
    let dir = r.conversation_dir().expect("a conversation is open");
    std::fs::read(dir.join(name)).unwrap_or_default()
}

fn finished_turn(r: &Rig, question: &str) {
    private_endpoint(r);
    r.send(question).unwrap();
    assert!(r.until(|e| super::completed_turns(e) == 1), "turn finished");
}

fn generate(r: &Rig) -> Result<DraftReply, SkillError> {
    let tab = r.tab();
    let id = tab.files().active_id().expect("an open conversation");
    r.rt.block_on(generate_in(&tab, &id, &AtomicBool::new(false)))
}

fn save(r: &Rig, text: &str, replace: bool) -> Result<SavedReply, SkillError> {
    let tab = r.tab();
    let id = tab.files().active_id().expect("an open conversation");
    let env: &dyn Env = &*tab.env;
    save_with(env, tab.device(), &id, text, replace, NOW)
}

fn export(
    r: &Rig,
    name: &str,
    target: &'static str,
    root: &Path,
    replace: bool,
) -> Result<ExportedReply, SkillError> {
    let tab = r.tab();
    let id = tab.files().active_id().expect("an open conversation");
    let env: &dyn Env = &*tab.env;
    export_with(env, tab.device(), &id, name, target, root, replace, NOW)
}

fn event(r: &Rig, kind: &str) -> Vec<serde_json::Value> {
    r.lines("events.jsonl")
        .into_iter()
        .filter(|l| l["type"] == kind)
        .collect()
}

fn write_builtin(r: &Rig, name: &str, text: &str) {
    let dir = r
        .env
        .home()
        .join("resources")
        .join("knowledge")
        .join("skills")
        .join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), text).unwrap();
}

/// An environment whose conversation files hold no open conversation: its
/// audit append fails (RL-10), so a save or export must not write anything.
struct DeadConv {
    inner: Arc<TestEnv>,
    files: ConversationFiles,
}

impl Env for DeadConv {
    fn home(&self) -> &Path {
        self.inner.home()
    }
    fn catalog(&self) -> &CatalogState {
        self.inner.catalog()
    }
    fn audit_queue(&self) -> &AuditQueue {
        self.inner.audit_queue()
    }
    fn sessions(&self) -> &DeviceSessions {
        self.inner.sessions()
    }
    fn conversation(&self) -> &ConversationFiles {
        &self.files
    }
    fn modes(&self) -> &crate::mode_state::ModeBook {
        self.inner.modes()
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        self.inner.vault()
    }
    fn skills(&self) -> Option<&serux_agent::skills::SkillScanner> {
        self.inner.skills()
    }
    #[cfg(test)]
    fn redactor_fault(&self) -> Option<serux_agent::redact::FaultSwitch> {
        self.inner.redactor_fault()
    }
}

#[test]
fn skill_draft_generates_from_finished_turns_with_no_tools_and_audits_before_showing() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    let (chat, meta) = (dir_file(&r, "chat.jsonl"), dir_file(&r, "meta.json"));
    assert!(ready_in(&r.tab()).unwrap());
    let id = r.ai.active_id_for(&r.key()).unwrap();

    let got = generate(&r).expect("draft");

    assert_eq!(got.text, DRAFT);
    assert_eq!(got.name.as_deref(), Some("uart-boot"));
    assert_eq!(got.version.as_deref(), Some("1.0.0"));
    assert_eq!(got.turns, 1);
    let req = &r.adapter.requests()[1];
    assert!(req.tools.is_empty(), "the draft request has no tools");
    let sent = format!("{:?}", req.history);
    assert!(sent.contains("uart 启动没输出"), "{sent}");
    assert!(sent.contains("fine"), "{sent}");
    let requests = event(&r, "llm.request");
    let drafted = requests
        .iter()
        .find(|e| e["payload"]["purpose"] == "skill_draft")
        .expect("a draft llm.request");
    assert_eq!(drafted["actor"], "ai");
    assert!(drafted["payload"]["turn"].is_null());
    assert_eq!(drafted["payload"]["endpoint_id"], "main");
    assert_eq!(drafted["payload"]["model"], "m1");
    assert!(drafted["payload"]["bytes"].as_u64().unwrap() > 0);
    assert!(drafted["payload"]["redaction_hits"].is_number());
    let generated = &event(&r, "skill_draft.generated")[0];
    assert_eq!(generated["actor"], "user");
    assert_eq!(generated["payload"]["conversation_id"], id.as_str());
    assert_eq!(generated["payload"]["source"], "conversation");
    assert_eq!(generated["payload"]["name"], "uart-boot");
    assert_eq!(generated["payload"]["turns"], 1);
    assert_eq!(dir_file(&r, "chat.jsonl"), chat, "chat.jsonl is unchanged");
    assert_eq!(dir_file(&r, "meta.json"), meta, "meta.json is unchanged");
    let log = String::from_utf8(dir_file(&r, "events.jsonl")).unwrap();
    assert!(!log.contains("串口启动失败的排查步骤"), "no draft text");
}

#[test]
fn skill_draft_without_a_finished_answer_is_not_ready_and_makes_no_request() {
    let fresh = rig(vec![answer()]);
    assert!(!ready_in(&fresh.tab()).unwrap());
    assert!(fresh.adapter.requests().is_empty());

    let r = rig(vec![Reply::Hang(vec![])]);
    private_endpoint(&r);
    r.send("uart 启动没输出").unwrap();
    assert!(r.rt.block_on(async {
        for _ in 0..3000 {
            if r.adapter.requests().len() == 1 {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        false
    }));
    let tab = r.tab();
    let id = tab.files().active_id().unwrap();
    assert!(!ready_in(&tab).unwrap());

    let got =
        r.rt.block_on(generate_in(&tab, &id, &AtomicBool::new(false)));

    assert_eq!(got, Err(SkillError::of("no_material")));
    assert_eq!(r.adapter.requests().len(), 1);
    assert!(event(&r, "llm.request")
        .iter()
        .all(|e| e["payload"]["purpose"] != "skill_draft"));
    r.conv().stop();
}

#[test]
fn skill_draft_redactor_failure_sends_nothing_and_writes_llm_error_with_purpose() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    r.env.fault.set(true);

    let got = generate(&r);

    assert_eq!(got, Err(SkillError::of("redaction")));
    assert_eq!(r.adapter.requests().len(), 1, "no draft request left");
    let errors = event(&r, "llm.error");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["payload"]["category"], "redaction");
    assert_eq!(errors[0]["payload"]["purpose"], "skill_draft");
    assert!(errors[0]["payload"]["turn"].is_null());
    assert!(event(&r, "llm.request")
        .iter()
        .all(|e| e["payload"]["purpose"] != "skill_draft"));
    assert!(event(&r, "skill_draft.generated").is_empty());
}

#[test]
fn skill_draft_with_a_known_credential_is_dropped_and_not_shown() {
    let text = format!("{DRAFT}\n令牌：{SECRET}\n");
    let r = rig(vec![answer(), draft_reply(&text)]);
    finished_turn(&r, "uart 启动没输出");

    let got = generate(&r);

    assert_eq!(got, Err(SkillError::of("credential")));
    assert!(event(&r, "skill_draft.generated").is_empty());
    let errors = event(&r, "llm.error");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["payload"]["purpose"], "skill_draft");
    let log = String::from_utf8(dir_file(&r, "events.jsonl")).unwrap();
    assert!(!log.contains("令牌"), "no draft text in the log");
}

#[test]
fn skill_draft_invalid_frontmatter_is_returned_as_text_and_check_lists_the_problems() {
    let r = rig(vec![answer(), draft_reply("no frontmatter at all")]);
    finished_turn(&r, "uart 启动没输出");

    let got = generate(&r).expect("the text is still a draft");
    assert_eq!(got.text, "no frontmatter at all");
    assert_eq!(got.name, None);
    assert_eq!(got.version, None);
    let generated = &event(&r, "skill_draft.generated")[0];
    assert!(generated["payload"]["name"].is_null());
    let tab = r.tab();
    let env: &dyn Env = &*tab.env;
    let check = check_with(env, tab.device(), &got.text).unwrap();
    assert_eq!(check.problems, ["frontmatter_invalid"]);
    assert_eq!(check.existing, "none");
    assert_eq!(
        save(&r, &got.text, false),
        Err(SkillError {
            kind: "invalid",
            existing: None,
            problems: vec!["frontmatter_invalid"],
        })
    );
    assert!(event(&r, "skill.saved").is_empty());
}

#[test]
fn skill_draft_stopped_before_it_starts_sends_nothing_and_keeps_no_error() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    let tab = r.tab();
    let id = tab.files().active_id().unwrap();
    let cancel = AtomicBool::new(true);

    let got = r.rt.block_on(generate_in(&tab, &id, &cancel));

    assert_eq!(got, Err(SkillError::of("cancelled")));
    assert_eq!(r.adapter.requests().len(), 1);
    assert!(event(&r, "llm.error").is_empty());
    assert!(event(&r, "skill_draft.generated").is_empty());
}

#[test]
fn skill_draft_save_writes_the_personal_file_and_the_scanner_lists_it() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    generate(&r).unwrap();
    let id = r.ai.active_id_for(&r.key()).unwrap();

    let got = save(&r, DRAFT, false).expect("saved");

    assert_eq!(got.name, "uart-boot");
    assert_eq!(got.version.as_deref(), Some("1.0.0"));
    assert_eq!(got.replaced, "none");
    let path = r
        .env
        .home()
        .join("skills")
        .join("uart-boot")
        .join("SKILL.md");
    assert_eq!(std::fs::read(&path).unwrap(), DRAFT.as_bytes());
    let saved = &event(&r, "skill.saved")[0];
    assert_eq!(saved["actor"], "user");
    assert_eq!(saved["payload"]["conversation_id"], id.as_str());
    assert_eq!(saved["payload"]["name"], "uart-boot");
    assert_eq!(saved["payload"]["version"], "1.0.0");
    assert_eq!(saved["payload"]["bytes"], DRAFT.len());
    assert_eq!(
        saved["payload"]["sha256"],
        serux_store::attach_image::sha256_hex(DRAFT.as_bytes()).as_str()
    );
    assert_eq!(saved["payload"]["replaced"], "none");
    assert!(saved["payload"]["device"].is_null());
    let listed = views(&r.env.skills().unwrap().catalog());
    let row = listed
        .iter()
        .find(|v| v.name == "uart-boot")
        .expect("the new Skill is listed");
    assert_eq!(row.source, "personal");
    assert_eq!(row.problem, None);
    assert_eq!(row.version.as_deref(), Some("1.0.0"));
}

#[test]
fn skill_draft_save_asks_before_replacing_a_personal_skill_and_then_overwrites() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    save(&r, DRAFT, false).unwrap();
    let newer = DRAFT.replace("1.0.0", "2.0.0");

    let asked = save(&r, &newer, false);

    assert_eq!(
        asked,
        Err(SkillError {
            kind: "needs_confirm",
            existing: Some("personal"),
            problems: Vec::new()
        })
    );
    let path = r
        .env
        .home()
        .join("skills")
        .join("uart-boot")
        .join("SKILL.md");
    assert_eq!(std::fs::read(&path).unwrap(), DRAFT.as_bytes());
    assert_eq!(
        event(&r, "skill.saved").len(),
        1,
        "no event before confirming"
    );
    assert_eq!(
        check_with(&*r.tab().env, None, &newer).unwrap().existing,
        "personal"
    );

    let overwritten = save(&r, &newer, true).expect("overwritten");
    assert_eq!(overwritten.replaced, "personal");
    assert_eq!(std::fs::read(&path).unwrap(), newer.as_bytes());
    let events = event(&r, "skill.saved");
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["payload"]["replaced"], "personal");
    assert_eq!(events[1]["payload"]["version"], "2.0.0");
}

#[test]
fn skill_draft_save_asks_before_overriding_a_builtin_skill() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    write_builtin(
        &r,
        "uart-boot",
        "---\nname: uart-boot\ndescription: 内置。\n---\nbody\n",
    );
    let check = check_with(&*r.tab().env, None, DRAFT).unwrap();
    assert_eq!(check.existing, "builtin");

    let asked = save(&r, DRAFT, false);

    assert_eq!(
        asked,
        Err(SkillError {
            kind: "needs_confirm",
            existing: Some("builtin"),
            problems: Vec::new()
        })
    );
    let path = r
        .env
        .home()
        .join("skills")
        .join("uart-boot")
        .join("SKILL.md");
    assert!(!path.exists());
    let got = save(&r, DRAFT, true).expect("override");
    assert_eq!(got.replaced, "builtin");
    assert_eq!(std::fs::read(&path).unwrap(), DRAFT.as_bytes());
}

#[test]
fn skill_draft_save_refuses_a_text_with_a_known_credential() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    let text = format!("{DRAFT}\n密码：{SECRET}\n");

    let got = save(&r, &text, false);

    assert_eq!(
        got,
        Err(SkillError {
            kind: "invalid",
            existing: None,
            problems: vec!["credential"]
        })
    );
    assert!(!r.env.home().join("skills").join("uart-boot").exists());
    assert!(event(&r, "skill.saved").is_empty());
}

#[test]
fn skill_draft_save_without_audit_writes_no_file() {
    let r = rig(vec![]);
    let dead = DeadConv {
        inner: Arc::clone(&r.env),
        files: ConversationFiles::new(r.env.home().to_path_buf()),
    };

    let got = save_with(&dead, None, "c", DRAFT, false, NOW);

    assert_eq!(got, Err(SkillError::of("audit")));
    assert!(!r.env.home().join("skills").join("uart-boot").exists());
}

#[test]
fn skill_export_copies_the_regular_files_and_audits_the_target_without_a_path() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    save(&r, DRAFT, false).unwrap();
    let skill = r.env.home().join("skills").join("uart-boot");
    std::fs::create_dir_all(skill.join("references")).unwrap();
    std::fs::write(skill.join("references").join("boot.md"), b"boot notes").unwrap();
    let root = r.env.home().join("export-root");

    let got = export(&r, "uart-boot", "codex", &root, false).expect("exported");

    assert_eq!(got.name, "uart-boot");
    assert_eq!(got.target, "codex");
    assert_eq!(got.files, 2);
    assert_eq!(got.bytes, DRAFT.len() + "boot notes".len());
    assert!(!got.replaced);
    let dest = root.join("uart-boot");
    assert_eq!(
        std::fs::read(dest.join("SKILL.md")).unwrap(),
        DRAFT.as_bytes()
    );
    assert_eq!(
        std::fs::read(dest.join("references").join("boot.md")).unwrap(),
        b"boot notes"
    );
    let exported = &event(&r, "skill.exported")[0];
    assert_eq!(exported["actor"], "user");
    assert_eq!(exported["payload"]["name"], "uart-boot");
    assert_eq!(exported["payload"]["version"], "1.0.0");
    assert_eq!(exported["payload"]["target"], "codex");
    assert_eq!(exported["payload"]["files"], 2);
    assert_eq!(
        exported["payload"]["bytes"],
        (DRAFT.len() + "boot notes".len()) as u64
    );
    assert_eq!(exported["payload"]["replaced"], false);
    let log = String::from_utf8(dir_file(&r, "events.jsonl")).unwrap();
    assert!(!log.contains("export-root"), "no path in the audit log");
}

#[test]
fn skill_export_asks_before_replacing_and_then_overwrites() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    save(&r, DRAFT, false).unwrap();
    let root = r.env.home().join("export-root");
    export(&r, "uart-boot", "folder", &root, false).unwrap();
    let newer = DRAFT.replace("1.0.0", "2.0.0");
    save(&r, &newer, true).unwrap();

    let asked = export(&r, "uart-boot", "folder", &root, false);

    assert_eq!(
        asked,
        Err(SkillError {
            kind: "needs_confirm",
            existing: Some("target"),
            problems: Vec::new()
        })
    );
    assert_eq!(event(&r, "skill.exported").len(), 1);
    assert_eq!(
        std::fs::read(root.join("uart-boot").join("SKILL.md")).unwrap(),
        DRAFT.as_bytes()
    );

    let replaced = export(&r, "uart-boot", "folder", &root, true).expect("overwritten");
    assert!(replaced.replaced);
    assert_eq!(
        std::fs::read(root.join("uart-boot").join("SKILL.md")).unwrap(),
        newer.as_bytes()
    );
    let events = event(&r, "skill.exported");
    assert_eq!(events.len(), 2);
    assert_eq!(events[1]["payload"]["replaced"], true);
    assert_eq!(events[1]["payload"]["target"], "folder");
}

#[test]
fn skill_export_refuses_a_builtin_skill_and_leaves_no_files() {
    let r = rig(vec![answer()]);
    finished_turn(&r, "uart 启动没输出");
    write_builtin(
        &r,
        "builtin-only",
        "---\nname: builtin-only\ndescription: 内置。\n---\nbody\n",
    );
    let root = r.env.home().join("export-root");

    let got = export(&r, "builtin-only", "claude-code", &root, false);

    assert_eq!(got, Err(SkillError::of("not_found")));
    assert!(!root.exists());
    assert!(event(&r, "skill.exported").is_empty());
}

#[test]
fn skill_export_without_audit_copies_nothing() {
    let r = rig(vec![answer(), draft_reply(DRAFT)]);
    finished_turn(&r, "uart 启动没输出");
    save(&r, DRAFT, false).unwrap();
    let dead = DeadConv {
        inner: Arc::clone(&r.env),
        files: ConversationFiles::new(r.env.home().to_path_buf()),
    };
    let root = r.env.home().join("export-root");

    let got = export_with(&dead, None, "c", "uart-boot", "codex", &root, false, NOW);

    assert_eq!(got, Err(SkillError::of("audit")));
    assert!(!root.join("uart-boot").exists());
}
