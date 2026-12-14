//! The tools of the inline chat (T149, spec Q15, DESIGN.md 4.9.2): a conversation
//! made with `ToolScope::ReadAndWeb` offers the read tools and, with a search
//! service, the web tools, never a tool that acts on a device. The model may name
//! one anyway: the loop refuses it before anything runs.

use super::*;
use crate::conversation::ToolScope;

const RUN: &str =
    r#"{"connection":"ssh:lab","command":"reboot","purpose":"p","expected_effect":"e"}"#;
const ASK: &str = r#"{"instruction":"Power-cycle the board.","expected_observation":"It boots."}"#;

fn inline_env(replies: Vec<Reply>) -> Env {
    let e = env_scoped(replies, 200_000, ToolScope::ReadAndWeb);
    e.rig.actions_on.store(true, Ordering::SeqCst);
    e
}

fn names(req: &serux_llm::TurnRequest) -> Vec<&'static str> {
    req.tools.iter().map(|t| t.name).collect()
}

#[test]
fn scope_the_inline_chat_offers_only_the_read_tools() {
    let e = inline_env(vec![answer("one")]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(false, Ordering::SeqCst);
    e.send("hi");
    assert!(e.until_event(completed));
    assert_eq!(
        names(&e.requests()[0]),
        [
            "list_connections",
            "read_terminal",
            "search_terminal",
            "read_attachment",
            "search_attachment",
            "read_pdf"
        ]
    );
}

#[test]
fn scope_the_inline_chat_adds_the_web_tools_with_a_search_service() {
    let e = inline_env(vec![answer("one")]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(true, Ordering::SeqCst);
    e.send("hi");
    assert!(e.until_event(completed));
    assert_eq!(
        names(&e.requests()[0]),
        [
            "list_connections",
            "read_terminal",
            "search_terminal",
            "read_attachment",
            "search_attachment",
            "read_pdf",
            "web_search",
            "web_fetch"
        ]
    );
}

#[test]
fn scope_the_inline_prompt_has_no_execution_rules_and_says_how_to_run_a_command() {
    for web in [false, true] {
        let e = inline_env(vec![answer("one")]);
        e.rig.tools.store(true, Ordering::SeqCst);
        e.rig.web_tools.store(web, Ordering::SeqCst);
        e.send("hi");
        assert!(e.until_event(completed));
        let system = e.requests()[0].system.as_ref().unwrap().as_str().to_owned();
        let expected = if web {
            crate::prompt::SYSTEM_PROMPT_INLINE_WEB
        } else {
            crate::prompt::SYSTEM_PROMPT_INLINE_NO_WEB
        };
        assert_eq!(system, expected);
        assert!(!system.contains("run_command"), "no execution rules");
        assert!(
            system.contains("side panel"),
            "says where a command can run"
        );
    }
}

#[test]
fn scope_an_execution_tool_the_model_names_anyway_is_refused_before_it_runs() {
    let e = inline_env(vec![
        calls(&[("a", "run_command", RUN), ("b", "request_user_action", ASK)]),
        answer("ok"),
    ]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.send("reboot it");
    assert!(e.until_event(completed));

    assert!(
        e.rig.runner.requests.lock().unwrap().is_empty(),
        "nothing reached the runner"
    );
    let results = last_results(&e.requests()[1]);
    assert_eq!(results.len(), 2);
    for (_, text, is_error) in &results {
        assert_eq!(text, crate::tool_loop::NOT_OFFERED_TEXT);
        assert!(is_error);
    }
}

#[test]
fn scope_a_read_tool_still_runs_in_the_inline_chat() {
    let e = inline_env(vec![
        calls(&[("a", "list_connections", "{}")]),
        answer("ok"),
    ]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.send("which connections?");
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert_eq!(results.len(), 1);
    assert_ne!(results[0].1, crate::tool_loop::NOT_OFFERED_TEXT);
}

#[test]
fn scope_the_refusal_names_its_code_and_where_the_command_can_run() {
    let text = crate::tool_loop::NOT_OFFERED_TEXT;
    assert!(text.starts_with("错误：not_offered。"), "{text}");
    assert!(text.contains("转到 AI 对话"), "{text}");
}

#[test]
fn scope_load_skill_named_in_the_inline_chat_is_refused() {
    let e = inline_env(vec![
        calls(&[("a", "load_skill", r#"{"name":"flash-check"}"#)]),
        answer("ok"),
    ]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.send("use the skill");
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert_eq!(results[0].1, crate::tool_loop::NOT_OFFERED_TEXT);
    assert!(results[0].2);
}

// T183, AC-221: the inline chat that may run read-only commands offers
// `run_command` and nothing else that acts on a device.
#[test]
fn scope_inline_run_offers_run_command_but_no_other_execution_tool() {
    use crate::conversation::ToolScope;
    assert!(ToolScope::InlineRun.offers("run_command"));
    assert!(ToolScope::InlineRun.offers("read_terminal"));
    for name in [
        "read_action_output",
        "send_keys",
        "login",
        "wait_for",
        "request_user_action",
        "load_skill",
        "ask_user",
    ] {
        assert!(!ToolScope::InlineRun.offers(name), "{name}");
    }
    // The read-only aside scope still has no execution tool.
    assert!(!ToolScope::ReadAndWeb.offers("run_command"));
}

#[test]
fn scope_inline_run_prompt_says_only_read_only_commands_run() {
    for prompt in [
        crate::prompt::SYSTEM_PROMPT_INLINE_RUN_WEB,
        crate::prompt::SYSTEM_PROMPT_INLINE_RUN_NO_WEB,
    ] {
        assert!(prompt.contains("run_command"), "{prompt}");
        assert!(prompt.contains("read-only"), "{prompt}");
        assert!(prompt.contains("side panel"), "{prompt}");
    }
}
