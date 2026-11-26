//! `run_command` and `read_action_output` in the tool loop (DESIGN.md 4.9.2,
//! T137): what the loop hands to the runner, what the model gets back, and what
//! it never does itself.

use super::*;

const RUN: &str = r#"{"connection":"ssh:lab","command":"uname -a","purpose":"kernel","expected_effect":"prints it"}"#;

fn run_env(replies: Vec<Reply>) -> Env {
    let e = env(replies);
    e.rig.actions_on.store(true, Ordering::SeqCst);
    e
}

#[test]
fn exec_loop_a_command_goes_to_the_runner_and_its_output_comes_back_untrusted() {
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("done")]);
    e.send("run it");
    assert!(e.until_event(completed));

    let seen = e.rig.runner.requests.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].call_id, "a");
    assert_eq!(seen[0].device, "thor-a");
    assert_eq!(seen[0].call.command, "uname -a");
    assert_eq!(seen[0].call.timeout_s, 30);
    assert_eq!(seen[0].call.channel, RunChannel::Exec);

    let results = last_results(&e.requests()[1]);
    assert_eq!(results.len(), 1);
    assert!(!results[0].2);
    assert!(results[0].1.contains("<device_output"));
    assert!(results[0].1.contains("hello"));
    assert!(results[0].1.contains("状态：succeeded，退出码：0"));
}

#[test]
fn exec_loop_the_result_is_redacted_again_before_it_enters_the_history() {
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("done")]);
    e.rig
        .runner
        .replies
        .lock()
        .unwrap()
        .push_back(RunReply::Ran(Box::new(ran("token sk-secret\n"))));
    e.send("run it");
    assert!(e.until_event(completed));
    let text = &last_results(&e.requests()[1])[0].1;
    assert!(!text.contains("sk-secret") && text.contains("<REDACTED:credential>"));
}

#[test]
fn exec_loop_a_rejection_is_an_error_result_and_the_turn_goes_on() {
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("ok")]);
    e.rig
        .runner
        .replies
        .lock()
        .unwrap()
        .push_back(RunReply::Rejected(Rejection::RejectedByUser(
            "not now".into(),
        )));
    e.send("run it");
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2, "a refusal is an error result");
    assert!(results[0].1.starts_with("错误：rejected_by_user"));
    assert!(results[0].1.contains("not now"));
}

#[test]
fn exec_loop_commands_of_one_answer_run_one_after_the_other_in_call_order() {
    let two = [("a", "run_command", RUN), ("b", "run_command", RUN)];
    let e = run_env(vec![calls(&two), answer("done")]);
    e.rig.runner.delay_ms.store(40, Ordering::SeqCst);
    e.send("run both");
    assert!(e.until_event(completed));

    assert_eq!(e.rig.runner.max_inflight.load(Ordering::SeqCst), 1);
    let order: Vec<String> = e
        .rig
        .runner
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.call_id.clone())
        .collect();
    assert_eq!(order, ["a", "b"]);
    let ids: Vec<String> = last_results(&e.requests()[1])
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(ids, ["a", "b"]);
}

#[test]
fn exec_loop_bad_input_never_reaches_the_runner() {
    let missing = r#"{"connection":"ssh:lab","command":"ls"}"#;
    let extra = r#"{"connection":"ssh:lab","command":"ls","purpose":"p","expected_effect":"e","nonce":"x"}"#;
    let list = [("a", "run_command", missing), ("b", "run_command", extra)];
    let e = run_env(vec![calls(&list), answer("ok")]);
    e.send("run");
    assert!(e.until_event(completed));
    assert!(e.rig.runner.requests.lock().unwrap().is_empty());
    let results = last_results(&e.requests()[1]);
    assert!(results.iter().all(|r| r.2));
    assert!(results[0].1.contains("purpose"));
    assert!(results[1].1.contains("nonce"));
}

#[test]
fn exec_loop_without_an_execution_environment_nothing_runs() {
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("ok")]);
    e.rig.actions_on.store(false, Ordering::SeqCst);
    e.send("run");
    assert!(e.until_event(completed));
    assert!(e.rig.runner.requests.lock().unwrap().is_empty());
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2);
}

#[test]
fn exec_loop_read_action_output_returns_a_wrapped_window() {
    let e = run_env(vec![
        calls(&[(
            "a",
            "read_action_output",
            r#"{"action_id":"act-1","offset":20}"#,
        )]),
        answer("ok"),
    ]);
    *e.rig.runner.window.lock().unwrap() = Some(Ok(OutputWindow {
        action_id: "act-1".into(),
        connection: "ssh:lab".into(),
        bytes: b"0123456789 sk-secret".to_vec(),
        offset: 20,
        total_bytes: 100,
        has_more: true,
    }));
    e.send("more");
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(!results[0].2);
    assert!(results[0].1.contains("<device_output"));
    assert!(results[0].1.contains("offset=40"));
    assert!(!results[0].1.contains("sk-secret"));
}

#[test]
fn exec_loop_read_action_output_of_an_unknown_action_is_an_error() {
    let e = run_env(vec![
        calls(&[("a", "read_action_output", r#"{"action_id":"act-9"}"#)]),
        answer("ok"),
    ]);
    *e.rig.runner.window.lock().unwrap() = Some(Err(OutputFail::NoSuchAction));
    e.send("more");
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2 && results[0].1.contains("no_such_action"));
}

#[test]
fn exec_loop_without_a_device_a_command_gets_the_fixed_error_and_nothing_runs() {
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("ok")]);
    e.conv.send("run".into(), vec![], None, false).unwrap();
    assert!(e.until_event(completed));
    assert!(e.rig.runner.requests.lock().unwrap().is_empty());
}

#[test]
fn exec_loop_stop_does_not_wait_for_a_running_command_and_sets_its_cancel_flag() {
    // RL-05: stop and takeover never wait for the agent loop or the runner.
    let e = run_env(vec![calls(&[("a", "run_command", RUN)]), answer("ok")]);
    e.rig.runner.delay_ms.store(60_000, Ordering::SeqCst);
    e.send("run it");
    assert!(e.until(|| !e.rig.runner.requests.lock().unwrap().is_empty()));

    let began = Instant::now();
    e.conv.stop();
    assert!(
        began.elapsed() < Duration::from_millis(200),
        "stop waits for nothing"
    );
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    let seen = e.rig.runner.requests.lock().unwrap().clone();
    assert!(
        seen[0].cancel.load(Ordering::SeqCst),
        "the runner is told to stop"
    );
    assert!(
        e.rig.tool_lines().is_empty(),
        "a stopped call is not recorded"
    );
}
