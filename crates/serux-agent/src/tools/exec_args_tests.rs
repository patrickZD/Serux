use serde_json::{json, Value};

use super::{
    parse, ExecTool, KeysArg, RunChannel, RunCommand, WaitArg, EXEC_TIMEOUT_MAX_S, EXEC_TIMEOUT_S,
    MAX_CARD_TEXT_CHARS, MAX_KEYS_TEXT, MAX_KEY_SEQUENCE, MAX_QUIET_MS, MAX_WAIT_PATTERN_CHARS,
};

fn base() -> Value {
    json!({
        "connection": "ssh:thor",
        "command": "uname -a",
        "purpose": "check kernel",
        "expected_effect": "prints the kernel version",
    })
}

fn run(input: &Value) -> RunCommand {
    match parse("run_command", input) {
        Ok(ExecTool::RunCommand(c)) => c,
        other => panic!("expected run_command, got {other:?}"),
    }
}

fn refused(name: &str, input: &Value) -> String {
    parse(name, input).expect_err("must be refused").0
}

#[test]
fn run_command_defaults_timeout_and_channel() {
    let c = run(&base());
    assert_eq!(c.connection, "ssh:thor");
    assert_eq!(c.command, "uname -a");
    assert_eq!(c.timeout_s, EXEC_TIMEOUT_S);
    assert_eq!(c.channel, RunChannel::Exec);
    assert_eq!(c.rollback, None);
}

#[test]
fn run_command_takes_every_optional_field() {
    let mut v = base();
    v["rollback"] = json!("rm /tmp/x");
    v["timeout_s"] = json!(EXEC_TIMEOUT_MAX_S);
    v["channel"] = json!("terminal");
    let c = run(&v);
    assert_eq!(c.rollback.as_deref(), Some("rm /tmp/x"));
    assert_eq!(c.timeout_s, EXEC_TIMEOUT_MAX_S);
    assert_eq!(c.channel, RunChannel::Terminal);
}

#[test]
fn a_blank_or_null_rollback_counts_as_not_given() {
    // OpenAI-compatible models fill every field of the schema and send "" when
    // there is nothing to undo, as for a read-only command. That is the same as
    // leaving the field out; whether an R2 command needs one is decided later.
    for blank in [json!(""), json!("   "), json!("\n\t"), Value::Null] {
        let mut v = base();
        v["rollback"] = blank.clone();
        assert_eq!(run(&v).rollback, None, "{blank}");
    }
}

#[test]
fn a_rollback_with_text_is_still_checked() {
    let mut v = base();
    v["rollback"] = json!("undo\u{7}it");
    assert!(refused("run_command", &v).contains("rollback"));
    v["rollback"] = json!(7);
    assert!(refused("run_command", &v).contains("rollback"));
}

#[test]
fn run_command_refuses_bad_input_and_names_only_the_field() {
    let cases: Vec<(&str, Value)> = vec![
        ("command", {
            let mut v = base();
            v["command"] = json!("   ");
            v
        }),
        ("timeout_s", {
            let mut v = base();
            v["timeout_s"] = json!(EXEC_TIMEOUT_MAX_S + 1);
            v
        }),
        ("timeout_s", {
            let mut v = base();
            v["timeout_s"] = json!(0);
            v
        }),
        ("channel", {
            let mut v = base();
            v["channel"] = json!("pty");
            v
        }),
        ("purpose", {
            let mut v = base();
            v.as_object_mut().expect("object").remove("purpose");
            v
        }),
        ("expected_effect", {
            let mut v = base();
            v["expected_effect"] = json!(7);
            v
        }),
        ("rollback", {
            let mut v = base();
            v["rollback"] = json!("x".repeat(5000));
            v
        }),
    ];
    for (field, input) in cases {
        let why = refused("run_command", &input);
        assert!(why.contains(field), "{field}: {why}");
    }
}

#[test]
fn blank_optional_fields_of_run_command_take_their_defaults() {
    // Models that fill every field send "" or null for what they do not need.
    let mut v = base();
    v["timeout_s"] = Value::Null;
    v["channel"] = json!("");
    v["rollback"] = json!(" ");
    let c = run(&v);
    assert_eq!(c.timeout_s, EXEC_TIMEOUT_S);
    assert_eq!(c.channel, RunChannel::Exec);
    assert_eq!(c.rollback, None);
    // A blank required field is still refused, and so is an unknown field.
    let mut empty = base();
    empty["command"] = json!("");
    assert!(refused("run_command", &empty).contains("command"));
    let mut unknown = base();
    unknown["nonce"] = json!("");
    assert!(refused("run_command", &unknown).contains("nonce"));
}

#[test]
fn blank_optional_fields_of_read_action_output_take_their_defaults() {
    let v = json!({"action_id": "act-1", "offset": null, "max_bytes": ""});
    let Ok(ExecTool::ReadActionOutput(r)) = parse("read_action_output", &v) else {
        panic!("expected read_action_output");
    };
    assert_eq!((r.offset, r.max_bytes), (0, 16 * 1024));
}

#[test]
fn send_keys_takes_the_one_that_is_filled_when_the_other_is_blank() {
    let base_keys = |keys: Value, text: Value| json!({"connection": "ssh:thor", "purpose": "leave the pager", "keys": keys, "text": text});
    let Ok(ExecTool::SendKeys(a)) = parse("send_keys", &base_keys(json!([]), json!("ls"))) else {
        panic!("expected send_keys");
    };
    assert_eq!(a.input, KeysArg::Text("ls".to_owned()));
    let Ok(ExecTool::SendKeys(b)) = parse("send_keys", &base_keys(json!(["enter"]), json!("")))
    else {
        panic!("expected send_keys");
    };
    assert_eq!(b.input, KeysArg::Named(vec!["enter".to_owned()]));
    // Both blank is still "give exactly one"; both filled too.
    assert!(refused("send_keys", &base_keys(json!([]), json!(""))).contains("keys"));
    assert!(refused("send_keys", &base_keys(json!(["enter"]), json!("ls"))).contains("keys"));
}

#[test]
fn wait_for_takes_the_one_that_is_filled_when_the_other_is_blank() {
    let wait = |pattern: Value, quiet: Value, timeout: Value| json!({"connection": "ssh:thor", "pattern": pattern, "quiet_ms": quiet, "timeout_s": timeout});
    let Ok(ExecTool::WaitFor(a)) = parse("wait_for", &wait(json!(""), json!(500), Value::Null))
    else {
        panic!("expected wait_for");
    };
    assert_eq!(
        (a.what, a.timeout_s),
        (WaitArg::QuietMs(500), EXEC_TIMEOUT_S)
    );
    let Ok(ExecTool::WaitFor(b)) =
        parse("wait_for", &wait(json!("login:"), Value::Null, json!("")))
    else {
        panic!("expected wait_for");
    };
    assert_eq!(b.what, WaitArg::Pattern("login:".to_owned()));
    assert!(refused("wait_for", &wait(json!(""), Value::Null, Value::Null)).contains("pattern"));
}

#[test]
fn an_unknown_field_is_refused_without_echoing_its_value() {
    let mut v = base();
    v["nonce"] = json!("SECRET-VALUE");
    let why = refused("run_command", &v);
    assert!(why.contains("nonce") && !why.contains("SECRET-VALUE"));
}

#[test]
fn a_command_with_a_nul_byte_is_refused() {
    let mut v = base();
    v["command"] = json!("ls\u{0}rm -rf /");
    assert!(refused("run_command", &v).contains("command"));
}

#[test]
fn read_action_output_defaults_and_bounds() {
    let v = json!({"action_id": "act-1"});
    let Ok(ExecTool::ReadActionOutput(r)) = parse("read_action_output", &v) else {
        panic!("expected read_action_output");
    };
    assert_eq!((r.offset, r.max_bytes), (0, 16 * 1024));
    let over = json!({"action_id": "act-1", "max_bytes": 16 * 1024 + 1});
    assert!(refused("read_action_output", &over).contains("max_bytes"));
    let neg = json!({"action_id": "act-1", "offset": -1});
    assert!(refused("read_action_output", &neg).contains("offset"));
    let none = json!({});
    assert!(refused("read_action_output", &none).contains("action_id"));
}

#[test]
fn only_the_execution_tools_are_known_here() {
    assert!(refused("read_terminal", &base()).contains("没有这个工具"));
    assert!(refused("run_command", &json!([])).contains("JSON 对象"));
}

// ---- send_keys ---------------------------------------------------------------

fn keys_call(extra: Value) -> Value {
    let mut v = json!({"connection": "com:thor", "purpose": "leave the pager"});
    v.as_object_mut()
        .expect("object")
        .extend(extra.as_object().expect("object").clone());
    v
}

#[test]
fn send_keys_takes_named_keys_or_text_and_never_both() {
    let named = keys_call(json!({"keys": ["up", "enter", "f5"]}));
    let Ok(ExecTool::SendKeys(k)) = parse("send_keys", &named) else {
        panic!("expected send_keys");
    };
    assert_eq!(
        k.input,
        KeysArg::Named(vec!["up".into(), "enter".into(), "f5".into()])
    );
    let text = keys_call(json!({"text": "root"}));
    let Ok(ExecTool::SendKeys(k)) = parse("send_keys", &text) else {
        panic!("expected send_keys");
    };
    assert_eq!(k.input, KeysArg::Text("root".into()));

    let both = keys_call(json!({"keys": ["enter"], "text": "x"}));
    assert!(refused("send_keys", &both).contains("keys"));
    let neither = keys_call(json!({}));
    assert!(refused("send_keys", &neither).contains("keys"));
}

#[test]
fn send_keys_refuses_unknown_names_empty_input_and_too_much_text() {
    for (field, extra) in [
        ("keys", json!({"keys": ["ctrl_d"]})),
        ("keys", json!({"keys": ["Enter"]})),
        ("keys", json!({"keys": []})),
        ("keys", json!({"keys": "enter"})),
        ("keys", json!({"keys": vec!["q"; MAX_KEY_SEQUENCE + 1]})),
        ("text", json!({"text": ""})),
        ("text", json!({"text": "x".repeat(MAX_KEYS_TEXT + 1)})),
        ("text", json!({"text": 5})),
    ] {
        let why = refused("send_keys", &keys_call(extra));
        assert!(why.contains(field), "{field}: {why}");
    }
    // The edge is accepted.
    let edge = keys_call(json!({"text": "x".repeat(MAX_KEYS_TEXT)}));
    assert!(parse("send_keys", &edge).is_ok());
    let mut no_purpose = keys_call(json!({"keys": ["enter"]}));
    no_purpose
        .as_object_mut()
        .expect("object")
        .remove("purpose");
    assert!(refused("send_keys", &no_purpose).contains("purpose"));
}

// ---- wait_for ----------------------------------------------------------------

#[test]
fn wait_for_takes_a_pattern_or_a_quiet_time_and_never_both() {
    let p = json!({"connection": "com:thor", "pattern": "login:"});
    let Ok(ExecTool::WaitFor(w)) = parse("wait_for", &p) else {
        panic!("expected wait_for");
    };
    assert_eq!(w.what, WaitArg::Pattern("login:".into()));
    assert_eq!(w.timeout_s, EXEC_TIMEOUT_S);
    let q = json!({"connection": "com:thor", "quiet_ms": 500, "timeout_s": 60});
    let Ok(ExecTool::WaitFor(w)) = parse("wait_for", &q) else {
        panic!("expected wait_for");
    };
    assert_eq!(w.what, WaitArg::QuietMs(500));
    assert_eq!(w.timeout_s, 60);

    let both = json!({"connection": "c", "pattern": "x", "quiet_ms": 500});
    assert!(refused("wait_for", &both).contains("pattern"));
    assert!(refused("wait_for", &json!({"connection": "c"})).contains("pattern"));
}

#[test]
fn wait_for_refuses_values_out_of_range() {
    for (field, extra) in [
        ("pattern", json!({"pattern": ""})),
        (
            "pattern",
            json!({"pattern": "x".repeat(MAX_WAIT_PATTERN_CHARS + 1)}),
        ),
        ("quiet_ms", json!({"quiet_ms": 0})),
        ("quiet_ms", json!({"quiet_ms": MAX_QUIET_MS + 1})),
        ("timeout_s", json!({"pattern": "x", "timeout_s": 0})),
        (
            "timeout_s",
            json!({"pattern": "x", "timeout_s": EXEC_TIMEOUT_MAX_S + 1}),
        ),
    ] {
        let mut v = json!({"connection": "c"});
        v.as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        let why = refused("wait_for", &v);
        assert!(why.contains(field), "{field}: {why}");
    }
}

// ---- login and request_user_action ---------------------------------------------

#[test]
fn login_names_a_credential_reference_and_nothing_else() {
    let ok = json!({"connection": "com:thor", "credential_ref": "thor-root"});
    let Ok(ExecTool::Login(l)) = parse("login", &ok) else {
        panic!("expected login");
    };
    assert_eq!(l.credential_ref.as_deref(), Some("thor-root"));
    // Neither credential_ref nor username → rejected.
    let bare = json!({"connection": "c"});
    assert!(refused("login", &bare).contains("credential_ref"));
    // Empty credential_ref → rejected (too short).
    let empty = json!({"connection": "c", "credential_ref": ""});
    assert!(refused("login", &empty).contains("credential_ref"));
}

#[test]
fn login_accepts_inline_username_and_password() {
    let ok = json!({"connection": "com:thor", "username": "root", "password": "pw"});
    let Ok(ExecTool::Login(l)) = parse("login", &ok) else {
        panic!("expected login");
    };
    assert_eq!(l.username.as_deref(), Some("root"));
    assert_eq!(l.password.as_deref(), Some("pw"));
    assert!(l.credential_ref.is_none());
}

#[test]
fn login_credential_ref_takes_priority_over_inline() {
    let ok = json!({
        "connection": "c",
        "credential_ref": "saved",
        "username": "root",
        "password": "pw"
    });
    let Ok(ExecTool::Login(l)) = parse("login", &ok) else {
        panic!("expected login");
    };
    assert_eq!(l.credential_ref.as_deref(), Some("saved"));
    assert_eq!(l.username.as_deref(), Some("root"));
}

#[test]
fn request_user_action_needs_both_texts_and_no_connection() {
    let ok = json!({
        "instruction": "Power-cycle the board.",
        "expected_observation": "The boot log starts again.",
    });
    let Ok(ExecTool::RequestUserAction(r)) = parse("request_user_action", &ok) else {
        panic!("expected request_user_action");
    };
    assert_eq!(r.instruction, "Power-cycle the board.");
    for field in ["instruction", "expected_observation"] {
        let mut v = ok.clone();
        v.as_object_mut().expect("object").remove(field);
        assert!(refused("request_user_action", &v).contains(field));
        let mut v = ok.clone();
        v[field] = json!("x".repeat(MAX_CARD_TEXT_CHARS + 1));
        assert!(refused("request_user_action", &v).contains(field));
    }
}
