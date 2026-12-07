//! Rating an answer (T159, DESIGN.md 3.6.5, 4.13.4). The window sends the item
//! id of the answer, a state, tags and a note; the backend finds the answer's
//! `chat.jsonl` line, writes the audit event `feedback.set` first and the
//! `feedback` line second (RL-10: no audit, no rating). A rating is written
//! into the tab's own conversation only, and never reaches the model.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use serux_store::chat::{ChatTurn, ChatWriter};
use serux_store::conversation::CHAT_FILE;
use serux_store::feedback::{self, Feedback, SkillUse};
use serux_types::event::{Actor, EventType};
use time::OffsetDateTime;

use crate::audit_queue::{AuditEntry, AuditSink, NO_DEVICE};
use crate::conversation_commands::CommandError;
use crate::conversation_sink::ConversationFiles;

/// What the window sends.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingIn {
    pub item_id: u64,
    pub state: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub key_step: bool,
    #[serde(default)]
    pub note: String,
}

/// The rating of one answer, as the window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RatingView {
    pub item_id: u64,
    pub state: String,
    pub tags: Vec<String>,
    pub key_step: bool,
    pub note: String,
}

/// What a rating records besides the person's choice.
pub struct RatingFacts {
    /// Every Skill the conversation loaded, with the turn that loaded it. A
    /// rating records those of its answer's turn (DESIGN.md 4.13.4).
    pub skills: Vec<(u64, SkillUse)>,
    pub device_model: Option<String>,
}

/// Write one rating of the answer on line `answer_seq`. The audit event goes
/// first; when it cannot be written nothing else is.
pub fn rate(
    files: &ConversationFiles,
    audit: &dyn AuditSink,
    answer_seq: u64,
    input: &RatingIn,
    facts: RatingFacts,
    secrets: &[&str],
    now: OffsetDateTime,
) -> Result<(), CommandError> {
    let Some((id, dir)) = files.open_dir() else {
        return Err(CommandError::NotOpen);
    };
    let Some(origin) = feedback::origin_of(&dir.join(CHAT_FILE), answer_seq) else {
        return Err(CommandError::InvalidInput {
            field: "itemId".to_owned(),
        });
    };
    let rating = Feedback {
        answer_seq,
        state: input.state.clone(),
        tags: input.tags.clone(),
        key_step: input.key_step,
        note: input.note.clone(),
        endpoint_id: origin.endpoint.clone(),
        model: origin.model.clone(),
        skills: skills_of_turn(&facts.skills, origin.turn),
        device_model: facts.device_model,
    };
    rating.check().map_err(|why| CommandError::InvalidInput {
        field: why.field().to_owned(),
    })?;
    // The note may not hold a credential: refuse before anything is written.
    if serux_store::chat::holds_secret(&rating.body(), secrets) {
        return Err(CommandError::InvalidInput {
            field: "note".to_owned(),
        });
    }
    let event = AuditEntry {
        ts: now,
        event_type: EventType::FeedbackSet,
        actor: Actor::User,
        payload: json!({
            "conversation_id": id,
            "answer_seq": answer_seq,
            "state": rating.state,
            "key_step": rating.key_step,
        }),
    };
    audit
        .append(NO_DEVICE, event)
        .map_err(|_| CommandError::Failed)?;
    let turn = ChatTurn {
        ts: now,
        turn: origin.turn,
        endpoint: &origin.endpoint,
        model: &origin.model,
    };
    let written = files.with_chat(&id, |writer: &mut ChatWriter| {
        writer.append_feedback(&turn, &rating, secrets)
    });
    match written {
        None => Err(CommandError::NotOpen),
        Some(Err(_)) => Err(CommandError::Failed),
        Some(Ok(_)) => Ok(()),
    }
}

/// The Skills of one turn, each once, in the order they were loaded.
fn skills_of_turn(all: &[(u64, SkillUse)], turn: u64) -> Vec<SkillUse> {
    let mut out: Vec<SkillUse> = Vec::new();
    for (_, skill) in all.iter().filter(|(t, _)| *t == turn) {
        if !out.iter().any(|s| s.name == skill.name) {
            out.push(skill.clone());
        }
    }
    out
}

/// The ratings of the final answers the conversation shows, last line of each.
pub fn ratings_of(dir: &Path, answers: &[(u64, u64)]) -> Vec<RatingView> {
    let latest = feedback::latest(&dir.join(CHAT_FILE));
    answers
        .iter()
        .filter_map(|(item_id, seq)| {
            latest.get(seq).map(|f| RatingView {
                item_id: *item_id,
                state: f.state.clone(),
                tags: f.tags.clone(),
                key_step: f.key_step,
                note: f.note.clone(),
            })
        })
        .collect()
}

mod commands {
    use std::sync::Arc;

    use serux_store::endpoints;
    use tauri::async_runtime::spawn_blocking;
    use tauri::State;
    use time::OffsetDateTime;

    use super::{rate, ratings_of, RatingFacts, RatingIn, RatingView};
    use crate::ai_commands::{load_secrets, AiState};
    use crate::checkpoint_commands::tab_of;
    use crate::conversation_commands::CommandError;
    use crate::conversation_hub::Tab;

    fn invalid(field: &str) -> CommandError {
        CommandError::InvalidInput {
            field: field.to_owned(),
        }
    }

    pub(crate) fn rate_in_tab(tab: &Tab, input: &RatingIn) -> Result<(), CommandError> {
        // The window sends an item id; the line of the answer is the backend's own record.
        let answer_seq = tab
            .conversation
            .answer_seq(input.item_id)
            .ok_or_else(|| invalid("itemId"))?;
        let env = &*tab.env;
        let loaded = endpoints::load(env.home()).map_err(|_| CommandError::Failed)?;
        let secrets = load_secrets(env, tab.device(), &loaded.endpoints, false)
            .map_err(|_| CommandError::Failed)?;
        let refs: Vec<&str> = secrets.iter().map(|s| s.as_str()).collect();
        let device_model = tab
            .device()
            .and_then(|d| env.catalog().device(d).ok())
            .and_then(|d| d.model_no);
        let skills = tab
            .conversation
            .loaded_skills()
            .into_iter()
            .map(|s| {
                let (turn, name, version) = (s.turn, s.name, s.version);
                (turn, serux_store::feedback::SkillUse { name, version })
            })
            .collect();
        let facts = RatingFacts {
            skills,
            device_model,
        };
        let files = tab.files();
        rate(
            files,
            files,
            answer_seq,
            input,
            facts,
            &refs,
            OffsetDateTime::now_utc(),
        )
    }

    /// Rate one final answer of the tab's own conversation (T159). Nothing is
    /// stored when the audit event cannot be written.
    #[tauri::command]
    pub async fn ai_feedback(
        key: Option<String>,
        item_id: u64,
        state: String,
        tags: Vec<String>,
        key_step: Option<bool>,
        note: String,
        ai: State<'_, AiState>,
    ) -> Result<(), CommandError> {
        let tab: Arc<Tab> = tab_of(&ai, &key, None)?;
        let input = RatingIn {
            item_id,
            state,
            tags,
            key_step: key_step.unwrap_or(false),
            note,
        };
        spawn_blocking(move || rate_in_tab(&tab, &input))
            .await
            .unwrap_or(Err(CommandError::Failed))
    }

    /// The ratings of the tab's final answers, last line of each, for the window
    /// to show when a conversation is opened again.
    #[tauri::command]
    pub async fn ai_feedback_list(
        key: Option<String>,
        ai: State<'_, AiState>,
    ) -> Result<Vec<RatingView>, CommandError> {
        let tab: Arc<Tab> = tab_of(&ai, &key, None)?;
        spawn_blocking(move || {
            let (_, dir) = tab.files().open_dir().ok_or(CommandError::NotOpen)?;
            Ok(ratings_of(&dir, &tab.conversation.answers()))
        })
        .await
        .unwrap_or(Err(CommandError::Failed))
    }
}

pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use serux_store::conversation::{create_with, CHAT_FILE};
    use serux_store::testutil::TempDir;
    use time::macros::datetime;

    use crate::audit_queue::AuditError;
    use crate::conversation_sink::Active;

    const NOW: OffsetDateTime = datetime!(2026-12-02 10:00:00 UTC);

    struct Rig {
        home: TempDir,
        files: ConversationFiles,
        dir: std::path::PathBuf,
    }

    /// An open conversation: line 0 is what the person asked, line 1 the answer.
    fn rig() -> Rig {
        let home = TempDir::new();
        let made = create_with(home.path(), NOW, &mut || 7).unwrap();
        let turn = ChatTurn {
            ts: NOW,
            turn: 1,
            endpoint: "ep",
            model: "m",
        };
        let mut chat = ChatWriter::open(&made.path.join(CHAT_FILE)).unwrap();
        let ask =
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]});
        chat.append_out(&turn, "p1", &ask, &[]).unwrap();
        let said = json!({"content": [{"type": "text", "text": "done"}]});
        chat.append_in(&turn, &said, None, &[]).unwrap();
        let files = ConversationFiles::new(home.path().to_path_buf());
        files.swap(Some(
            Active::open(made.path.clone(), &made.id, true).unwrap(),
        ));
        Rig {
            home,
            files,
            dir: made.path,
        }
    }

    fn facts() -> RatingFacts {
        RatingFacts {
            skills: Vec::new(),
            device_model: Some("N60".to_owned()),
        }
    }

    fn skill(name: &str, version: Option<&str>) -> SkillUse {
        SkillUse {
            name: name.to_owned(),
            version: version.map(str::to_owned),
        }
    }

    #[test]
    fn feedback_rate_records_the_skills_the_answers_turn_loaded_once_each() {
        let r = rig();
        let facts = RatingFacts {
            skills: vec![
                (1, skill("flash-check", Some("1.0.0"))),
                (1, skill("flash-check", Some("1.0.0"))),
                (1, skill("uart-debug", None)),
                (2, skill("other-turn", None)),
            ],
            device_model: None,
        };

        rate(
            &r.files,
            &r.files,
            1,
            &input("not_resolved", ""),
            facts,
            &[],
            NOW,
        )
        .unwrap();

        let row = &feedback_rows(&r)[0];
        assert_eq!(
            row["body"]["skills"],
            json!([
                {"name": "flash-check", "version": "1.0.0"},
                {"name": "uart-debug", "version": null},
            ])
        );
    }

    fn input(state: &str, note: &str) -> RatingIn {
        RatingIn {
            item_id: 3,
            state: state.to_owned(),
            tags: vec!["too_vague".to_owned()],
            key_step: false,
            note: note.to_owned(),
        }
    }

    fn rate_it(r: &Rig, seq: u64, i: &RatingIn, secrets: &[&str]) -> Result<(), CommandError> {
        rate(&r.files, &r.files, seq, i, facts(), secrets, NOW)
    }

    fn lines_of(path: &std::path::Path) -> Vec<Value> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn feedback_rows(r: &Rig) -> Vec<Value> {
        lines_of(&r.dir.join(CHAT_FILE))
            .into_iter()
            .filter(|l| l["kind"] == "feedback")
            .collect()
    }

    fn feedback_events(r: &Rig) -> Vec<Value> {
        lines_of(&r.dir.join("events.jsonl"))
            .into_iter()
            .filter(|l| l["type"] == "feedback.set")
            .collect()
    }

    struct DeadAudit;
    impl AuditSink for DeadAudit {
        fn append(&self, _device: &str, _entry: AuditEntry) -> Result<(), AuditError> {
            Err(AuditError::Failed)
        }
    }

    #[test]
    fn feedback_rate_writes_the_audit_event_without_the_note_and_then_the_row_of_the_answer() {
        let r = rig();

        rate_it(&r, 1, &input("not_resolved", "canary-note-text"), &[]).unwrap();

        let events = feedback_events(&r);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["actor"], "user");
        assert_eq!(events[0]["payload"]["answer_seq"], 1);
        assert_eq!(events[0]["payload"]["state"], "not_resolved");
        assert_eq!(
            events[0]["payload"]["conversation_id"],
            r.files.active_id().unwrap()
        );
        let log = std::fs::read_to_string(r.dir.join("events.jsonl")).unwrap();
        assert!(!log.contains("canary-note-text") && !log.contains("too_vague"));
        let rows = feedback_rows(&r);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["seq"], 2, "the row takes the next line number");
        assert_eq!(
            (rows[0]["endpoint"].as_str(), rows[0]["model"].as_str()),
            (Some("ep"), Some("m"))
        );
        assert_eq!(rows[0]["body"]["answer_seq"], 1);
        assert_eq!(rows[0]["body"]["device_model"], "N60");
        assert_eq!(rows[0]["body"]["note"], "canary-note-text");
    }

    #[test]
    fn feedback_rate_stores_nothing_when_the_audit_event_cannot_be_written() {
        let r = rig();

        let got = rate(
            &r.files,
            &DeadAudit,
            1,
            &input("not_resolved", ""),
            facts(),
            &[],
            NOW,
        );

        assert_eq!(got, Err(CommandError::Failed));
        assert!(feedback_rows(&r).is_empty());
    }

    #[test]
    fn feedback_rate_refuses_what_is_not_valid_and_writes_neither_event_nor_row() {
        let r = rig();
        let too_long = "x".repeat(201);
        let cases = [
            (1, input("maybe", ""), "state"),
            (1, input("not_resolved", &too_long), "note"),
            (0, input("not_resolved", ""), "itemId"),
            (9, input("not_resolved", ""), "itemId"),
        ];
        for (seq, i, field) in cases {
            let got = rate_it(&r, seq, &i, &[]);
            assert_eq!(
                got,
                Err(CommandError::InvalidInput {
                    field: field.to_owned()
                }),
                "{field}"
            );
        }

        assert!(feedback_rows(&r).is_empty());
        assert!(feedback_events(&r).is_empty());
    }

    #[test]
    fn feedback_rate_refuses_a_note_that_holds_a_credential() {
        let r = rig();

        let got = rate_it(
            &r,
            1,
            &input("not_resolved", "the password is hunter2-canary"),
            &["hunter2-canary"],
        );

        assert_eq!(
            got,
            Err(CommandError::InvalidInput {
                field: "note".to_owned()
            })
        );
        assert!(feedback_rows(&r).is_empty());
        assert!(feedback_events(&r).is_empty());
    }

    #[test]
    fn feedback_rate_needs_an_open_conversation() {
        let home = TempDir::new();
        let files = ConversationFiles::new(home.path().to_path_buf());

        let got = rate(
            &files,
            &files,
            1,
            &input("not_resolved", ""),
            facts(),
            &[],
            NOW,
        );

        assert_eq!(got, Err(CommandError::NotOpen));
        let _ = &r_unused(&home);
    }

    fn r_unused(_h: &TempDir) {}

    #[test]
    fn feedback_ratings_show_the_last_row_of_each_answer_and_leave_out_a_taken_back_one() {
        let r = rig();
        rate_it(&r, 1, &input("not_resolved", ""), &[]).unwrap();
        rate_it(&r, 1, &input("resolved_partial", "better"), &[]).unwrap();

        let shown = ratings_of(&r.dir, &[(3, 1), (5, 4)]);

        assert_eq!(shown.len(), 1);
        assert_eq!(
            (
                shown[0].item_id,
                shown[0].state.as_str(),
                shown[0].note.as_str()
            ),
            (3, "resolved_partial", "better")
        );
        let none = RatingIn {
            item_id: 3,
            state: "none".to_owned(),
            tags: Vec::new(),
            key_step: false,
            note: String::new(),
        };
        rate_it(&r, 1, &none, &[]).unwrap();
        assert!(ratings_of(&r.dir, &[(3, 1)]).is_empty());
    }

    #[test]
    fn feedback_rows_do_not_break_the_line_numbers_the_turns_write() {
        let r = rig();
        rate_it(&r, 1, &input("not_resolved", ""), &[]).unwrap();

        let next = r
            .files
            .with_chat(&r.files.active_id().unwrap(), |w| Ok(w.next_seq()))
            .unwrap()
            .unwrap();

        assert_eq!(next, 3);
        let _ = &r.home;
    }

    #[test]
    fn feedback_rate_audits_the_key_step_as_a_flag_without_any_text() {
        let r = rig();
        let mut i = input("none", "");
        i.tags.clear();
        i.key_step = true;

        rate_it(&r, 1, &i, &[]).unwrap();

        let events = lines_of(&r.dir.join("events.jsonl"));
        let set: Vec<_> = events
            .iter()
            .filter(|e| e["type"] == "feedback.set")
            .collect();
        assert_eq!(set.len(), 1);
        assert_eq!(set[0]["payload"]["key_step"], true);
        assert_eq!(set[0]["payload"]["state"], "none");
        assert_eq!(
            ratings_of(&r.dir, &[(3, 1)]).len(),
            1,
            "a key step alone is shown"
        );
    }
}
