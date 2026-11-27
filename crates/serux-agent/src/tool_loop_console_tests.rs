//! `send_keys`, `wait_for` and `login` in the tool loop (DESIGN.md 4.9.2, T138):
//! what the loop hands to the runner and what the model gets back.

use super::*;
use crate::console_actions::{ConsoleCall, LoggedIn, WaitOutcome};
use crate::tools::KeysArg;

const KEYS: &str = r#"{"connection":"com:thor","purpose":"leave the pager","keys":["q"]}"#;
const WAIT: &str = r#"{"connection":"com:thor","pattern":"login:"}"#;
const LOGIN: &str = r#"{"connection":"com:thor","credential_ref":"thor-root"}"#;

fn console_env(replies: Vec<Reply>) -> Env {
    let e = env(replies);
    e.rig.actions_on.store(true, Ordering::SeqCst);
    e
}

fn requests(e: &Env) -> Vec<ConsoleRequest> {
    e.rig.runner.console_requests.lock().unwrap().clone()
}

#[test]
fn console_loop_keys_go_to_the_runner_and_the_state_comes_back() {
    let e = console_env(vec![calls(&[("a", "send_keys", KEYS)]), answer("done")]);
    e.send("get out of the pager");
    assert!(e.until_event(completed));

    let seen = requests(&e);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].call_id, "a");
    assert_eq!(seen[0].device, "thor-a");
    let ConsoleCall::SendKeys(k) = &seen[0].call else {
        panic!("a send_keys call");
    };
    assert_eq!(k.input, KeysArg::Named(vec!["q".into()]));

    let results = last_results(&e.requests()[1]);
    assert!(!results[0].2, "{results:?}");
    assert!(results[0].1.contains("控制台现在的状态：shell_idle"));
}

#[test]
fn console_loop_a_wait_returns_untrusted_output_redacted() {
    let e = console_env(vec![calls(&[("a", "wait_for", WAIT)]), answer("done")]);
    e.rig
        .runner
        .console_replies
        .lock()
        .unwrap()
        .push_back(ConsoleReply::Waited(WaitOutcome {
            connection: "com:thor".into(),
            matched: true,
            ended: "matched".into(),
            state: "login_prompt".into(),
            output_tail: "thor login: sk-secret".into(),
            waited_ms: 900,
        }));
    e.send("wait for the prompt");
    assert!(e.until_event(completed));
    let ConsoleCall::WaitFor(w) = &requests(&e)[0].call else {
        panic!("a wait_for call");
    };
    assert_eq!(w.timeout_s, 30);
    let text = &last_results(&e.requests()[1])[0].1;
    assert!(
        text.contains("<device_output") && text.contains("匹配：是"),
        "{text}"
    );
    assert!(!text.contains("sk-secret") && text.contains("<REDACTED:credential>"));
}

#[test]
fn console_loop_a_failed_login_is_an_error_and_a_good_one_is_not() {
    let e = console_env(vec![
        calls(&[("a", "login", LOGIN)]),
        calls(&[("b", "login", LOGIN)]),
        answer("done"),
    ]);
    let fail = ConsoleReply::LoggedIn(LoggedIn {
        action_id: "act-1".into(),
        status: ActionStatus::Failed,
        state_after: "login_prompt".into(),
        reason: Some("auth_failed".into()),
        decision: "R1，用户批准".into(),
    });
    let good = ConsoleReply::LoggedIn(LoggedIn {
        action_id: "act-2".into(),
        status: ActionStatus::Succeeded,
        state_after: "shell_idle".into(),
        reason: None,
        decision: "R1，用户批准".into(),
    });
    e.rig
        .runner
        .console_replies
        .lock()
        .unwrap()
        .extend([fail, good]);
    e.send("log in");
    assert!(e.until_event(completed));
    let first = &results_of(&e.requests()[1], e.requests()[1].history.len() - 1)[0];
    assert!(
        first.2 && first.1.starts_with("错误：auth_failed"),
        "{first:?}"
    );
    let second = &last_results(&e.requests()[2])[0];
    assert!(!second.2, "{second:?}");
}

#[test]
fn console_loop_a_refusal_is_a_named_error() {
    let e = console_env(vec![calls(&[("a", "login", LOGIN)]), answer("done")]);
    e.rig
        .runner
        .console_replies
        .lock()
        .unwrap()
        .push_back(ConsoleReply::Rejected(Rejection::NoCredential));
    e.send("log in");
    assert!(e.until_event(completed));
    let r = &last_results(&e.requests()[1])[0];
    assert!(r.2 && r.1.starts_with("错误：no_credential"), "{r:?}");
}

#[test]
fn console_loop_bad_input_never_reaches_the_runner() {
    let both = r#"{"connection":"c","purpose":"p","keys":["q"],"text":"x"}"#;
    let unknown = r#"{"connection":"c","purpose":"p","keys":["ctrl_d"]}"#;
    let bad_wait = r#"{"connection":"c","pattern":"x","quiet_ms":5}"#;
    let password = r#"{"connection":"c","credential_ref":"r","password":"hunter2"}"#;
    let list = [
        ("a", "send_keys", both),
        ("b", "send_keys", unknown),
        ("c", "wait_for", bad_wait),
        ("d", "login", password),
    ];
    let e = console_env(vec![calls(&list), answer("ok")]);
    e.send("go");
    assert!(e.until_event(completed));
    assert!(requests(&e).is_empty());
    let results = last_results(&e.requests()[1]);
    assert_eq!(results.len(), 4);
    assert!(results.iter().all(|r| r.2));
    assert!(!results[3].1.contains("hunter2"), "values are not echoed");
}

#[test]
fn console_loop_keys_and_commands_of_one_answer_never_overlap() {
    let run =
        r#"{"connection":"com:thor","command":"uname -a","purpose":"p","expected_effect":"e"}"#;
    let list = [
        ("a", "send_keys", KEYS),
        ("b", "run_command", run),
        ("c", "wait_for", WAIT),
    ];
    let e = console_env(vec![calls(&list), answer("done")]);
    e.rig.runner.delay_ms.store(30, Ordering::SeqCst);
    e.send("do all three");
    assert!(e.until_event(completed));
    assert_eq!(e.rig.runner.max_inflight.load(Ordering::SeqCst), 1);
    let ids: Vec<String> = last_results(&e.requests()[1])
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(ids, ["a", "b", "c"], "results in the order of the calls");
}

#[test]
fn console_loop_without_a_device_or_a_runner_nothing_runs() {
    let e = console_env(vec![calls(&[("a", "send_keys", KEYS)]), answer("ok")]);
    e.conv.send("go".into(), vec![], None, false).unwrap();
    assert!(e.until_event(completed));
    assert!(requests(&e).is_empty());

    let e = console_env(vec![calls(&[("a", "send_keys", KEYS)]), answer("ok")]);
    e.rig.actions_on.store(false, Ordering::SeqCst);
    e.send("go");
    assert!(e.until_event(completed));
    assert!(requests(&e).is_empty());
    assert!(last_results(&e.requests()[1])[0].2);
}

#[test]
fn console_loop_stop_does_not_wait_for_a_call_and_sets_its_cancel_flag() {
    let e = console_env(vec![calls(&[("a", "wait_for", WAIT)]), answer("ok")]);
    e.rig.runner.delay_ms.store(60_000, Ordering::SeqCst);
    e.send("wait");
    assert!(e.until(|| !requests(&e).is_empty()));
    let began = Instant::now();
    e.conv.stop();
    assert!(began.elapsed() < Duration::from_millis(200));
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    assert!(requests(&e)[0].cancel.load(Ordering::SeqCst));
}
