use serde_json::{json, Value};

use super::{parse, ExecTool, RunChannel, RunCommand, EXEC_TIMEOUT_MAX_S, EXEC_TIMEOUT_S};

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
