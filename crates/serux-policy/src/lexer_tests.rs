//! Tests of the lexer and the wrapper stripping (T121, AC-159). Table driven:
//! each class has cases that must be read as written and cases that must not.

use crate::command::{Command, Connector, RedirOp, Wrapper};
use crate::error::PolicyError;
use crate::{analyze, MAX_WRAPPER_DEPTH};

fn lex(input: &str) -> Vec<Command> {
    analyze(input).unwrap_or_else(|e| panic!("{input:?}: {e}"))
}

fn words(cmd: &Command) -> Vec<&str> {
    cmd.argv.iter().map(|w| w.text.as_str()).collect()
}

fn first(input: &str) -> Command {
    lex(input).remove(0)
}

fn err(input: &str) -> PolicyError {
    analyze(input).expect_err(input)
}

// --- words, quotes, escapes -------------------------------------------------

#[test]
fn plain_words_are_split_on_blanks() {
    for (input, want) in [
        ("ls", vec!["ls"]),
        ("ls -l /tmp", vec!["ls", "-l", "/tmp"]),
        ("  ls \t -l  ", vec!["ls", "-l"]),
    ] {
        assert_eq!(words(&first(input)), want, "{input:?}");
    }
}

#[test]
fn quotes_and_escapes_make_one_word() {
    for (input, want) in [
        ("echo 'a b'", vec!["echo", "a b"]),
        (r#"echo "a b""#, vec!["echo", "a b"]),
        (r"echo a\ b", vec!["echo", "a b"]),
        (r#"echo "a \" b""#, vec!["echo", r#"a " b"#]),
        (r#"echo 'a"b' "c'd""#, vec!["echo", r#"a"b"#, "c'd"]),
        ("echo ''", vec!["echo", ""]),
        (r"echo 'a\nb'", vec!["echo", r"a\nb"]),
        ("echo a'b'\"c\"", vec!["echo", "abc"]),
    ] {
        assert_eq!(words(&first(input)), want, "{input:?}");
    }
}

#[test]
fn a_quoted_operator_is_just_text() {
    let c = lex(r#"echo ";" '&&' "|" '>'"#);
    assert_eq!(c.len(), 1);
    assert_eq!(words(&c[0]), vec!["echo", ";", "&&", "|", ">"]);
    assert!(c[0].redirects.is_empty());
}

#[test]
fn a_line_continuation_joins_the_lines() {
    assert_eq!(words(&first("ls \\\n-l")), vec!["ls", "-l"]);
}

#[test]
fn expansions_mark_a_word_dynamic_and_quotes_that_stop_them_do_not() {
    for (input, dynamic) in [
        ("echo $HOME", true),
        ("echo ${HOME}", true),
        ("echo $?", true),
        ("echo \"$HOME\"", true),
        ("echo *.c", true),
        ("echo a?c", true),
        ("echo [ab]", true),
        ("echo ~/x", true),
        ("echo {a,b}", true),
        ("echo '$HOME'", false),
        ("echo '*.c'", false),
        ("echo \"*.c\"", false),
        (r"echo \$HOME", false),
        ("echo cost$", false),
        ("echo a~b", false),
    ] {
        let c = first(input);
        assert_eq!(c.argv[1].dynamic, dynamic, "{input:?}");
    }
}

// --- separators -------------------------------------------------------------

#[test]
fn separators_cut_the_line_into_commands_and_keep_how_they_join() {
    let c = lex("a; b && c || d | e & f");
    let names: Vec<&str> = c.iter().map(|c| c.program().unwrap_or("")).collect();
    assert_eq!(names, vec!["a", "b", "c", "d", "e", "f"]);
    let then: Vec<Option<Connector>> = c.iter().map(|c| c.then).collect();
    assert_eq!(
        then,
        vec![
            Some(Connector::Seq),
            Some(Connector::And),
            Some(Connector::Or),
            Some(Connector::Pipe),
            Some(Connector::Background),
            None
        ]
    );
}

#[test]
fn a_line_break_separates_and_blank_lines_do_not_matter() {
    let c = lex("a\n\n b\n");
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].then, Some(Connector::Seq));
}

#[test]
fn a_trailing_semicolon_or_ampersand_is_fine() {
    assert_eq!(lex("a;").len(), 1);
    assert_eq!(lex("a &").len(), 1);
    assert_eq!(first("a &").then, Some(Connector::Background));
}

#[test]
fn a_separator_with_no_command_is_an_error() {
    for input in [
        "a &&", "a ||", "a |", "; a", "a ;; b", "&& a", "| a", "a && ; b",
    ] {
        assert_eq!(err(input), PolicyError::EmptyCommand, "{input:?}");
    }
}

// --- redirects --------------------------------------------------------------

#[test]
fn redirects_are_taken_out_of_the_arguments() {
    for (input, op, target) in [
        ("echo hi > /tmp/x", RedirOp::Out, "/tmp/x"),
        ("echo hi >/tmp/x", RedirOp::Out, "/tmp/x"),
        ("echo hi>/tmp/x", RedirOp::Out, "/tmp/x"),
        ("echo hi 1> /tmp/x", RedirOp::Out, "/tmp/x"),
        ("echo hi >> /tmp/x", RedirOp::Append, "/tmp/x"),
        ("cmd 2> /tmp/e", RedirOp::ErrOut, "/tmp/e"),
        ("cmd 2>>/tmp/e", RedirOp::ErrAppend, "/tmp/e"),
        ("cmd &> /tmp/a", RedirOp::AllOut, "/tmp/a"),
        ("cmd &>> /tmp/a", RedirOp::AllAppend, "/tmp/a"),
        ("cmd >& /tmp/a", RedirOp::AllOut, "/tmp/a"),
        ("cmd < /tmp/in", RedirOp::In, "/tmp/in"),
        ("cmd 3> /tmp/f", RedirOp::Out, "/tmp/f"),
        ("cmd >| /tmp/f", RedirOp::Out, "/tmp/f"),
    ] {
        let c = first(input);
        assert_eq!(c.redirects.len(), 1, "{input:?}");
        assert_eq!(c.redirects[0].op, op, "{input:?}");
        assert_eq!(
            c.redirects[0].target.as_ref().map(|w| w.text.as_str()),
            Some(target),
            "{input:?}"
        );
        assert!(
            !words(&c).contains(&target),
            "{input:?} left the file in argv"
        );
    }
}

#[test]
fn joining_streams_writes_no_file() {
    for input in ["cmd 2>&1", "cmd >&2", "cmd 1>&2", "cmd >&-"] {
        let c = first(input);
        assert_eq!(c.redirects.len(), 1, "{input:?}");
        assert_eq!(c.redirects[0].op, RedirOp::Dup, "{input:?}");
        assert!(c.redirects[0].target.is_none(), "{input:?}");
        assert!(!c.redirects[0].op.writes_file());
    }
}

#[test]
fn several_redirects_keep_their_order() {
    let c = first("cmd > /tmp/a 2> /tmp/b < /tmp/c");
    let ops: Vec<RedirOp> = c.redirects.iter().map(|r| r.op).collect();
    assert_eq!(ops, vec![RedirOp::Out, RedirOp::ErrOut, RedirOp::In]);
    assert_eq!(words(&c), vec!["cmd"]);
}

#[test]
fn a_digit_argument_before_a_redirect_is_not_a_descriptor_when_quoted_or_spaced() {
    let c = first("echo 2 > /tmp/x");
    assert_eq!(words(&c), vec!["echo", "2"]);
    assert_eq!(c.redirects[0].op, RedirOp::Out);
    let c = first("echo '2'> /tmp/x");
    assert_eq!(words(&c), vec!["echo", "2"]);
    assert_eq!(c.redirects[0].op, RedirOp::Out);
}

#[test]
fn a_redirect_target_with_an_expansion_is_dynamic() {
    let c = first("cmd > $OUT");
    assert!(c.redirects[0].target.as_ref().is_some_and(|w| w.dynamic));
}

#[test]
fn a_redirect_with_no_file_is_an_error() {
    for input in ["cmd >", "cmd 2>>", "cmd > ;", "cmd < | x"] {
        assert_eq!(err(input), PolicyError::MissingRedirectTarget, "{input:?}");
    }
}

// --- text the lexer does not read: the command is U ---------------------------

#[test]
fn substitutions_and_heredocs_mark_the_command() {
    for (input, why) in [
        ("echo $(id)", PolicyError::CommandSubstitution),
        ("echo \"$(id)\"", PolicyError::CommandSubstitution),
        ("echo `id`", PolicyError::Backtick),
        ("echo \"`id`\"", PolicyError::Backtick),
        ("diff <(a) <(b)", PolicyError::ProcessSubstitution),
        ("tee >(cat)", PolicyError::ProcessSubstitution),
        ("cat <<EOF", PolicyError::Heredoc),
        ("cat <<-EOF", PolicyError::Heredoc),
        ("cat <<< word", PolicyError::Heredoc),
    ] {
        assert_eq!(first(input).unclassifiable, Some(why), "{input:?}");
    }
}

#[test]
fn text_inside_single_quotes_or_escaped_is_not_a_substitution() {
    for input in [
        "echo '$(id)'",
        "echo '`id`'",
        r"echo \$\(id\)",
        r"echo \`id\`",
        "echo '<(x)'",
        "echo '<<EOF'",
    ] {
        assert_eq!(first(input).unclassifiable, None, "{input:?}");
    }
}

#[test]
fn what_runs_inside_a_substitution_is_listed_too() {
    // A forbidden command must not be hidden behind one that is only unclear.
    let c = lex("echo $(reboot)");
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].unclassifiable, Some(PolicyError::CommandSubstitution));
    assert_eq!(words(&c[1]), vec!["reboot"]);

    let c = lex("echo `rm -rf /tmp/x; id`");
    assert!(c.iter().any(|c| words(c) == vec!["rm", "-rf", "/tmp/x"]));
    assert!(c.iter().any(|c| words(c) == vec!["id"]));

    let c = lex("echo $(echo $(reboot))");
    assert!(c.iter().any(|c| words(c) == vec!["reboot"]));
}

#[test]
fn a_command_next_to_an_unclear_one_is_still_a_command() {
    let c = lex("dd of=/dev/mmcblk0 ; echo $(id)");
    assert_eq!(c[0].unclassifiable, None);
    assert_eq!(words(&c[0]), vec!["dd", "of=/dev/mmcblk0"]);
    assert_eq!(c[1].unclassifiable, Some(PolicyError::CommandSubstitution));
}

#[test]
fn programs_that_run_built_text_mark_the_command() {
    for (input, why) in [
        ("eval ls", PolicyError::EvalLike),
        ("exec ls", PolicyError::EvalLike),
        ("source ./x", PolicyError::EvalLike),
        (". ./x", PolicyError::EvalLike),
        ("xargs rm", PolicyError::Xargs),
        ("sh -c ls", PolicyError::ShellDashC),
        ("bash -c 'ls'", PolicyError::ShellDashC),
        ("bash -lc ls", PolicyError::ShellDashC),
        ("dash -c ls", PolicyError::ShellDashC),
        ("bash -x -c ls", PolicyError::ShellDashC),
    ] {
        assert_eq!(first(input).unclassifiable, Some(why), "{input:?}");
    }
}

#[test]
fn the_same_words_as_arguments_or_other_shell_use_are_not_marked() {
    for input in [
        "echo eval",
        "echo sh -c",
        "bash script.sh",
        "bash --version",
        "ls source",
        "cat . ",
    ] {
        assert_eq!(first(input).unclassifiable, None, "{input:?}");
    }
}

#[test]
fn a_program_that_is_not_literal_is_marked() {
    for input in ["$CMD x", "./*.sh", "${X}y"] {
        assert_eq!(
            first(input).unclassifiable,
            Some(PolicyError::DynamicProgram),
            "{input:?}"
        );
    }
}

// --- text that cannot be cut at all ------------------------------------------

#[test]
fn text_that_cannot_be_cut_is_an_error() {
    for (input, why) in [
        ("echo 'a", PolicyError::UnterminatedQuote),
        ("echo \"a", PolicyError::UnterminatedQuote),
        ("echo a\\", PolicyError::TrailingBackslash),
        ("echo $(id", PolicyError::UnbalancedSubstitution),
        ("echo `id", PolicyError::UnbalancedSubstitution),
        ("cat <(id", PolicyError::UnbalancedSubstitution),
        ("(ls)", PolicyError::Subshell),
        ("ls )", PolicyError::Subshell),
        ("f() { ls; }", PolicyError::Subshell),
        ("# comment", PolicyError::Comment),
        ("ls # reboot", PolicyError::Comment),
    ] {
        assert_eq!(err(input), why, "{input:?}");
    }
}

#[test]
fn a_hash_inside_a_word_is_text() {
    assert_eq!(words(&first("echo a#b")), vec!["echo", "a#b"]);
    assert_eq!(words(&first("echo '#x'")), vec!["echo", "#x"]);
    assert_eq!(words(&first("echo $#")), vec!["echo", "$#"]);
}

#[test]
fn no_text_is_a_command_of_no_words() {
    assert!(lex("").is_empty());
    assert!(lex("   \n  ").is_empty());
}

// --- wrappers ---------------------------------------------------------------

#[test]
fn a_wrapper_is_taken_off_and_remembered() {
    for (input, inner, wrappers) in [
        ("sudo ls -l", vec!["ls", "-l"], vec![Wrapper::Sudo]),
        ("sudo -n ls", vec!["ls"], vec![Wrapper::Sudo]),
        ("sudo -u root ls", vec!["ls"], vec![Wrapper::Sudo]),
        ("sudo -E -H -S ls", vec!["ls"], vec![Wrapper::Sudo]),
        ("sudo -nE ls", vec!["ls"], vec![Wrapper::Sudo]),
        ("sudo -- ls", vec!["ls"], vec![Wrapper::Sudo]),
        ("env FOO=1 ls", vec!["ls"], vec![Wrapper::Env]),
        ("env -i FOO=1 ls", vec!["ls"], vec![Wrapper::Env]),
        ("env -u HOME ls", vec!["ls"], vec![Wrapper::Env]),
        ("FOO=1 BAR=2 ls", vec!["ls"], vec![Wrapper::Env]),
        ("timeout 5 ls", vec!["ls"], vec![Wrapper::Timeout]),
        ("timeout 1.5s ls", vec!["ls"], vec![Wrapper::Timeout]),
        (
            "timeout -s KILL -k 2 10m ls",
            vec!["ls"],
            vec![Wrapper::Timeout],
        ),
        ("nice ls", vec!["ls"], vec![Wrapper::Nice]),
        ("nice -n 5 ls", vec!["ls"], vec![Wrapper::Nice]),
        ("nice -5 ls", vec!["ls"], vec![Wrapper::Nice]),
        ("ionice -c 2 -n 7 ls", vec!["ls"], vec![Wrapper::Ionice]),
        ("stdbuf -oL ls", vec!["ls"], vec![Wrapper::Stdbuf]),
        ("stdbuf -i 0 -o L ls", vec!["ls"], vec![Wrapper::Stdbuf]),
        ("nohup ls", vec!["ls"], vec![Wrapper::Nohup]),
        (
            "sudo -E env FOO=1 timeout 5 ls",
            vec!["ls"],
            vec![Wrapper::Sudo, Wrapper::Env, Wrapper::Timeout],
        ),
    ] {
        let c = first(input);
        assert_eq!(c.unclassifiable, None, "{input:?}");
        assert_eq!(words(&c), inner, "{input:?}");
        assert_eq!(c.wrappers, wrappers, "{input:?}");
    }
}

#[test]
fn only_sudo_and_nohup_raise_the_floor() {
    assert!(first("sudo ls").has_risk_floor());
    assert!(first("nohup ls").has_risk_floor());
    for input in ["env X=1 ls", "timeout 5 ls", "nice ls", "ls"] {
        assert!(!first(input).has_risk_floor(), "{input:?}");
    }
}

#[test]
fn env_and_nice_alone_are_left_as_they_are() {
    for input in ["env", "env -i", "nice"] {
        let c = first(input);
        assert_eq!(c.unclassifiable, None, "{input:?}");
        assert!(c.wrappers.is_empty(), "{input:?}");
        assert_eq!(
            c.program(),
            Some(input.split(' ').next().unwrap_or("")),
            "{input:?}"
        );
    }
}

#[test]
fn a_wrapper_with_something_unknown_makes_the_command_unclear() {
    for (input, why) in [
        ("sudo -i", PolicyError::UnknownWrapperOption),
        ("sudo -s", PolicyError::UnknownWrapperOption),
        ("sudo -e /etc/x", PolicyError::UnknownWrapperOption),
        ("sudo -p x ls", PolicyError::UnknownWrapperOption),
        ("sudo --login ls", PolicyError::UnknownWrapperOption),
        ("sudo -u", PolicyError::UnknownWrapperOption),
        ("sudo", PolicyError::WrapperWithoutCommand),
        ("env -x ls", PolicyError::UnknownWrapperOption),
        ("timeout abc ls", PolicyError::UnknownWrapperOption),
        ("timeout 5", PolicyError::WrapperWithoutCommand),
        ("timeout", PolicyError::WrapperWithoutCommand),
        (
            "timeout --foreground 5 ls",
            PolicyError::UnknownWrapperOption,
        ),
        ("nice -n x ls", PolicyError::UnknownWrapperOption),
        ("ionice -p 1", PolicyError::UnknownWrapperOption),
        ("stdbuf -oX ls", PolicyError::UnknownWrapperOption),
        ("nohup", PolicyError::WrapperWithoutCommand),
        ("sudo $X ls", PolicyError::DynamicProgram),
        ("sudo -u $U ls", PolicyError::UnknownWrapperOption),
    ] {
        assert_eq!(first(input).unclassifiable, Some(why), "{input:?}");
    }
}

#[test]
fn a_leading_assignment_that_changes_what_runs_is_unclear() {
    for input in [
        "PATH=/tmp/x ls",
        "LD_PRELOAD=/tmp/x.so ls",
        "LD_LIBRARY_PATH=/tmp ls",
        "IFS=x ls",
        "BASH_ENV=/tmp/x ls",
        "env PATH=/tmp/x ls",
        "sudo env LD_PRELOAD=/x ls",
    ] {
        assert_eq!(
            first(input).unclassifiable,
            Some(PolicyError::DangerousAssignment),
            "{input:?}"
        );
    }
    assert_eq!(first("FOO=1 ls").unclassifiable, None);
    assert_eq!(first("MY_PATH=1 ls").unclassifiable, None);
}

#[test]
fn what_is_run_through_a_wrapper_is_judged_as_if_run_directly() {
    for (input, why) in [
        ("sudo eval x", PolicyError::EvalLike),
        ("timeout 5 bash -c x", PolicyError::ShellDashC),
        ("env FOO=1 xargs ls", PolicyError::Xargs),
        ("nohup sh -c 'sleep 9'", PolicyError::ShellDashC),
    ] {
        assert_eq!(first(input).unclassifiable, Some(why), "{input:?}");
    }
}

#[test]
fn redirects_of_a_wrapped_command_stay_with_it() {
    let c = first("sudo ls > /etc/x");
    assert_eq!(words(&c), vec!["ls"]);
    assert_eq!(c.wrappers, vec![Wrapper::Sudo]);
    assert_eq!(
        c.redirects[0].target.as_ref().map(|w| w.text.as_str()),
        Some("/etc/x")
    );
}

#[test]
fn wrappers_are_taken_off_in_each_command_of_a_line() {
    let c = lex("sudo ls | grep x && sudo reboot");
    assert_eq!(c.len(), 3);
    assert_eq!(c[0].wrappers, vec![Wrapper::Sudo]);
    assert!(c[1].wrappers.is_empty());
    assert_eq!(words(&c[2]), vec!["reboot"]);
}

#[test]
fn nesting_is_allowed_to_the_limit_and_not_beyond() {
    assert_eq!(MAX_WRAPPER_DEPTH, 4);
    let at_limit = format!("{}ls", "sudo ".repeat(MAX_WRAPPER_DEPTH));
    let c = first(&at_limit);
    assert_eq!(c.unclassifiable, None);
    assert_eq!(c.wrappers.len(), MAX_WRAPPER_DEPTH);

    let over = format!("{}ls", "sudo ".repeat(MAX_WRAPPER_DEPTH + 1));
    assert_eq!(first(&over).unclassifiable, Some(PolicyError::TooDeep));
}

// --- the reasons read as text -----------------------------------------------

#[test]
fn every_reason_has_words_for_the_log() {
    let all = [
        PolicyError::UnterminatedQuote,
        PolicyError::TrailingBackslash,
        PolicyError::UnbalancedSubstitution,
        PolicyError::Subshell,
        PolicyError::Comment,
        PolicyError::EmptyCommand,
        PolicyError::MissingRedirectTarget,
        PolicyError::CommandSubstitution,
        PolicyError::Backtick,
        PolicyError::ProcessSubstitution,
        PolicyError::Heredoc,
        PolicyError::EvalLike,
        PolicyError::ShellDashC,
        PolicyError::Xargs,
        PolicyError::DynamicProgram,
        PolicyError::DangerousAssignment,
        PolicyError::UnknownWrapperOption,
        PolicyError::WrapperWithoutCommand,
        PolicyError::TooDeep,
    ];
    for why in all {
        assert!(!why.to_string().is_empty(), "{why:?}");
    }
}
