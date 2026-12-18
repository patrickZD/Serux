//! Decision and approval of one AI command (T137, DESIGN.md 4.8.4, 4.8.5,
//! 4.13.3, AC-161, AC-162): what is written before a person is asked, and what
//! the person's answer can and cannot do.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serux_agent::actions::Rejection;
use serux_agent::tools::{RunChannel, RunCommand};
use serux_agent::web::BoxFuture;
use serux_console::{ActionEvent, ActionLog, AuditFailure};
use serux_llm::{RedactError, Redactor};
use serux_policy::{ApprovalBook, ConsoleAccepts, Nonce, Rule, LINUX_SHELL};
use serux_types::event::EventType;
use serux_types::permission::{Mode, RuleDecision, RuleLayer};

use super::{approve, Answer, Approvals, Card, Gate, Proposal};

/// Answers from a script. An approval echoes the nonce of the card it was shown.
#[derive(Default)]
struct Script {
    replies: Mutex<VecDeque<Reply>>,
    asked: AtomicUsize,
    cards: Mutex<Vec<Card>>,
}

enum Reply {
    Approve { ack: bool, edited: Option<String> },
    Remember(super::Remember),
    Reject(&'static str),
}

impl Approvals for Script {
    fn ask<'a>(&'a self, card: Card, _cancel: Arc<AtomicBool>) -> BoxFuture<'a, Answer> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let nonce = card.nonce.clone();
        self.cards.lock().unwrap().push(card);
        let reply = self.replies.lock().unwrap().pop_front();
        Box::pin(async move {
            match reply {
                Some(Reply::Approve { ack, edited }) => Answer::Approve {
                    nonce,
                    acknowledged: ack,
                    edited,
                    remember: None,
                },
                Some(Reply::Remember(scope)) => Answer::Approve {
                    nonce,
                    acknowledged: true,
                    edited: None,
                    remember: Some(scope),
                },
                Some(Reply::Reject(reason)) => Answer::Reject {
                    reason: reason.to_owned(),
                },
                None => std::future::pending().await,
            }
        })
    }
}

#[derive(Default)]
struct MemLog {
    events: Mutex<Vec<ActionEvent>>,
    fail_on: Mutex<Option<EventType>>,
}

impl ActionLog for MemLog {
    fn append(&self, event: ActionEvent) -> Result<(), AuditFailure> {
        if *self.fail_on.lock().unwrap() == Some(event.event_type) {
            return Err(AuditFailure);
        }
        self.events.lock().unwrap().push(event);
        Ok(())
    }
}

impl MemLog {
    fn types(&self) -> Vec<EventType> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.event_type)
            .collect()
    }
}

struct Mask;
impl Redactor for Mask {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        Ok(raw.replace("sk-secret", "<REDACTED>"))
    }
}

fn call(command: &str, rollback: Option<&str>) -> RunCommand {
    RunCommand {
        connection: "ssh:lab".into(),
        command: command.into(),
        purpose: "p".into(),
        expected_effect: "e".into(),
        rollback: rollback.map(str::to_owned),
        timeout_s: 30,
        channel: RunChannel::Exec,
    }
}

fn gate<'a>(mode: Mode, rules: &'a [Rule]) -> Gate<'a> {
    Gate {
        mode,
        console_state: None,
        accepts: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules,
        profile: &[],
        r0_only: false,
    }
}

struct Rig {
    book: Mutex<ApprovalBook>,
    log: MemLog,
    script: Script,
    counter: Mutex<u8>,
}

impl Rig {
    fn new(replies: Vec<Reply>) -> Self {
        let rig = Self {
            book: Mutex::new(ApprovalBook::default()),
            log: MemLog::default(),
            script: Script::default(),
            counter: Mutex::new(0),
        };
        rig.script.replies.lock().unwrap().extend(replies);
        rig
    }

    fn run(&self, gate: &Gate<'_>, c: &RunCommand) -> Result<super::Approval, Rejection> {
        self.propose(gate, &Proposal::command(c, "call-1"))
    }

    /// Keys, with the level the policy gave them.
    fn run_keys(
        &self,
        gate: &Gate<'_>,
        text: &str,
        risk: serux_types::risk::Risk,
    ) -> Result<super::Approval, Rejection> {
        let proposal = Proposal {
            kind: "send_keys",
            call_id: "call-1",
            connection: "ssh:lab",
            channel: "terminal",
            text,
            purpose: "leave the pager",
            expected_effect: "",
            rollback: None,
            fixed: Some(risk),
            suggestion: None,
            model: "",
            linked_device: None,
        };
        self.propose(gate, &proposal)
    }

    fn propose(
        &self,
        gate: &Gate<'_>,
        proposal: &Proposal<'_>,
    ) -> Result<super::Approval, Rejection> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut next = || {
            let mut n = self.counter.lock().unwrap();
            *n += 1;
            Nonce::from_random([*n; 16])
        };
        rt.block_on(approve(
            &self.book,
            gate,
            "act-1",
            proposal,
            &self.log,
            &Mask,
            &self.script,
            &mut next,
            Arc::new(AtomicBool::new(false)),
        ))
    }
}

#[test]
fn keys_that_need_a_person_are_asked_about_and_audited_as_keys() {
    use serux_types::risk::Risk::R1;
    let rig = Rig::new(vec![Reply::Approve {
        ack: false,
        edited: None,
    }]);
    let got = rig
        .run_keys(&gate(Mode::Ask, &[]), "ctrl_c", R1)
        .expect("approved");
    assert_eq!(got.approved.action().command, "ctrl_c");
    assert_eq!(got.approved.risk(), R1);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 1);
    let card = rig.script.cards.lock().unwrap()[0].clone();
    assert!(!card.strong);

    let events = rig.log.events.lock().unwrap();
    assert_eq!(events[0].event_type, EventType::ActionProposed);
    assert_eq!(events[0].payload["kind"], "send_keys");
    assert_eq!(events[0].payload["command"], "ctrl_c");
    assert_eq!(events[0].payload["channel"], "terminal");
    assert_eq!(events[1].payload["risk"], "R1");
    assert_eq!(events[1].payload["verdict"], "ask");
}

#[test]
fn keys_at_r0_go_without_asking_and_auto_mode_lets_r1_through() {
    use serux_types::risk::Risk::{R0, R1};
    let rig = Rig::new(vec![]);
    rig.run_keys(&gate(Mode::Ask, &[]), "q", R0).expect("R0");
    rig.run_keys(&gate(Mode::Auto, &[]), "enter", R1)
        .expect("R1 in auto");
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn forbidden_keys_and_observe_mode_refuse_before_anyone_is_asked() {
    use serux_types::risk::Risk::{R1, R3};
    let rig = Rig::new(vec![]);
    let why = rig
        .run_keys(&gate(Mode::Auto, &[]), "rm -rf /", R3)
        .expect_err("forbidden");
    assert_eq!(why, Rejection::Forbidden);
    let why = rig
        .run_keys(&gate(Mode::Observe, &[]), "enter", R1)
        .expect_err("observe");
    assert_eq!(why, Rejection::ObserveMode);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn keys_cannot_be_edited_into_a_command_on_the_card() {
    use serux_types::risk::Risk::R1;
    let rig = Rig::new(vec![Reply::Approve {
        ack: false,
        edited: Some("reboot".into()),
    }]);
    let why = rig
        .run_keys(&gate(Mode::Ask, &[]), "enter", R1)
        .expect_err("not editable");
    assert!(matches!(why, Rejection::RejectedByUser(_)));
}

#[test]
fn a_deny_rule_does_not_reach_keys() {
    use serux_types::risk::Risk::R0;
    let rules = [Rule {
        id: "no-q".into(),
        decision: RuleDecision::Deny,
        console: None,
        pattern: "q".into(),
        note: String::new(),
        layer: RuleLayer::User,
    }];
    let rig = Rig::new(vec![]);
    rig.run_keys(&gate(Mode::Ask, &rules), "q", R0)
        .expect("rules are about command lines");
}

#[test]
fn a_read_command_is_allowed_without_asking_and_proposal_and_decision_are_written_first() {
    let rig = Rig::new(vec![]);
    let got = rig
        .run(&gate(Mode::Ask, &[]), &call("uname -a", None))
        .expect("allowed");
    assert_eq!(got.approved.action().command, "uname -a");
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
    assert_eq!(
        rig.log.types(),
        [EventType::ActionProposed, EventType::ActionDecided]
    );
}

#[test]
fn the_audit_text_is_redacted_and_names_the_decision() {
    let rig = Rig::new(vec![]);
    rig.run(&gate(Mode::Ask, &[]), &call("echo sk-secret", None))
        .expect("allowed");
    let events = rig.log.events.lock().unwrap();
    let text = serde_json::to_string(&events.iter().map(|e| &e.payload).collect::<Vec<_>>())
        .expect("json");
    assert!(!text.contains("sk-secret") && text.contains("<REDACTED>"));
    let decided = &events[1].payload;
    assert_eq!(decided["risk"], "R0");
    assert_eq!(decided["verdict"], "allow");
    assert_eq!(decided["mode"], "ask");
}

#[test]
fn a_high_risk_command_without_a_rollback_is_refused_before_anyone_is_asked() {
    let rig = Rig::new(vec![]);
    let why = rig
        .run(&gate(Mode::Ask, &[]), &call("reboot", None))
        .expect_err("refused");
    assert_eq!(why, Rejection::RollbackRequired);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_high_risk_command_needs_the_person_to_tick_the_acknowledgement() {
    let rig = Rig::new(vec![Reply::Approve {
        ack: true,
        edited: None,
    }]);
    let got = rig
        .run(&gate(Mode::Auto, &[]), &call("reboot", Some("power cycle")))
        .expect("approved");
    assert_eq!(got.approved.action().command, "reboot");
    let cards = rig.script.cards.lock().unwrap();
    assert!(cards[0].strong, "no mode skips the strong card (RL-02)");

    let rig = Rig::new(vec![Reply::Approve {
        ack: false,
        edited: None,
    }]);
    let why = rig
        .run(&gate(Mode::Auto, &[]), &call("reboot", Some("x")))
        .expect_err("not approved without the tick");
    assert!(matches!(why, Rejection::RejectedByUser(_)));
}

#[test]
fn a_forbidden_command_is_never_asked_about() {
    let rig = Rig::new(vec![]);
    let why = rig
        .run(&gate(Mode::Auto, &[]), &call("rm -rf /", Some("none")))
        .expect_err("forbidden");
    assert_eq!(why, Rejection::Forbidden);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
    assert_eq!(
        rig.log.types(),
        [
            EventType::ActionProposed,
            EventType::ActionDecided,
            EventType::ActionRejected
        ]
    );
}

#[test]
fn observe_mode_and_a_console_that_does_not_accept_refuse_with_their_own_names() {
    let rig = Rig::new(vec![]);
    let why = rig
        .run(&gate(Mode::Observe, &[]), &call("uname", None))
        .expect_err("observe");
    assert_eq!(why, Rejection::ObserveMode);

    let mut closed = gate(Mode::Ask, &[]);
    closed.accepts = ConsoleAccepts::No;
    closed.console_state = Some("login_prompt");
    let why = rig.run(&closed, &call("uname", None)).expect_err("console");
    assert_eq!(why, Rejection::ConsoleState("login_prompt".into()));
}

#[test]
fn a_deny_rule_refuses_and_names_the_rule() {
    let rules = [Rule {
        id: "no-uname".into(),
        decision: RuleDecision::Deny,
        console: None,
        pattern: "uname *".into(),
        note: String::new(),
        layer: RuleLayer::User,
    }];
    let rig = Rig::new(vec![]);
    let why = rig
        .run(&gate(Mode::Ask, &rules), &call("uname -a", None))
        .expect_err("rule");
    assert_eq!(why, Rejection::RuleDenied("no-uname".into()));
}

#[test]
fn the_person_can_refuse_and_the_reason_goes_to_the_model_and_the_audit() {
    let rig = Rig::new(vec![Reply::Reject("not on a live board")]);
    let why = rig
        .run(&gate(Mode::Ask, &[]), &call("mkdir /tmp/x", None))
        .expect_err("refused");
    assert_eq!(why, Rejection::RejectedByUser("not on a live board".into()));
    let events = rig.log.events.lock().unwrap();
    let last = events.last().expect("event");
    assert_eq!(last.event_type, EventType::ActionRejected);
    assert_eq!(last.payload["reason"], "not on a live board");
    assert_eq!(last.payload["by"], "user");
    assert!(!rig.book.lock().unwrap().is_pending("act-1"));
}

#[test]
fn an_edit_that_raises_the_risk_is_shown_again_before_it_runs() {
    let rig = Rig::new(vec![
        Reply::Approve {
            ack: false,
            edited: Some("reboot".into()),
        },
        Reply::Approve {
            ack: true,
            edited: None,
        },
    ]);
    let got = rig
        .run(&gate(Mode::Ask, &[]), &call("mkdir /tmp/x", None))
        .expect("approved after the second look");
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 2);
    assert_eq!(got.approved.action().command, "reboot");
}

#[test]
fn nothing_is_asked_when_the_proposal_cannot_be_written() {
    let rig = Rig::new(vec![]);
    *rig.log.fail_on.lock().unwrap() = Some(EventType::ActionProposed);
    let why = rig
        .run(&gate(Mode::Ask, &[]), &call("uname", None))
        .expect_err("audit");
    assert_eq!(why, Rejection::AuditFailed);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_stopped_wait_leaves_no_token_behind() {
    // No scripted answer: the card waits. Dropping the future is a stop (RL-05).
    let rig = Rig::new(vec![]);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let mut next = || Nonce::from_random([7; 16]);
    let g = gate(Mode::Ask, &[]);
    let c = call("mkdir /tmp/x", None);
    let proposal = Proposal::command(&c, "call-1");
    let waited = rt.block_on(async {
        let ask = approve(
            &rig.book,
            &g,
            "act-1",
            &proposal,
            &rig.log,
            &Mask,
            &rig.script,
            &mut next,
            Arc::new(AtomicBool::new(false)),
        );
        tokio::time::timeout(std::time::Duration::from_millis(50), ask).await
    });
    assert!(waited.is_err(), "still waiting for the person");
    assert!(!rig.book.lock().unwrap().is_pending("act-1"));
}

#[test]
fn the_card_names_its_channel_and_says_when_the_terminal_has_unsent_input() {
    let rig = Rig::new(vec![Reply::Approve {
        ack: false,
        edited: None,
    }]);
    let mut g = gate(Mode::Ask, &[]);
    g.console_state = Some("shell_dirty");
    rig.run(&g, &call("mkdir /tmp/x", None)).unwrap();
    let card = rig.script.cards.lock().unwrap()[0].clone();
    assert_eq!(card.channel, "exec");
    assert_eq!(card.call_id, "call-1");
    assert!(card.dirty);
    assert!(card.can_remember);
}

#[test]
fn a_plain_card_keeps_what_the_person_asked_to_remember() {
    use super::Remember;
    let rig = Rig::new(vec![Reply::Remember(Remember::Device)]);
    let got = rig
        .run(&gate(Mode::Ask, &[]), &call("mkdir /tmp/x", None))
        .unwrap();
    assert_eq!(got.remember, Some(Remember::Device));
}

#[test]
fn a_strong_card_never_remembers() {
    use super::Remember;
    let rig = Rig::new(vec![Reply::Remember(Remember::Session)]);
    let got = rig
        .run(&gate(Mode::Ask, &[]), &call("reboot", Some("serial")))
        .unwrap();
    assert_eq!(got.remember, None);
}

#[test]
fn keys_never_offer_or_keep_a_rule() {
    use super::Remember;
    use serux_types::risk::Risk::R1;
    let rig = Rig::new(vec![Reply::Remember(Remember::Device)]);
    let got = rig
        .run_keys(&gate(Mode::Ask, &[]), "ctrl_c", R1)
        .expect("approved");
    assert_eq!(got.remember, None);
    assert!(!rig.script.cards.lock().unwrap()[0].can_remember);
}

// T183, AC-221: a gate that lets read-only commands through refuses everything
// above R0 after the decision, with no card, whatever the mode or the rules.
#[test]
fn inline_r0_only_runs_r0_and_refuses_everything_above_it() {
    let rig = Rig::new(vec![]);
    for mode in [Mode::Ask, Mode::Auto] {
        let mut g = gate(mode, &[]);
        g.r0_only = true;
        assert!(rig.run(&g, &call("uname -a", None)).is_ok(), "{mode:?}");
        for command in ["systemctl restart sshd", "reboot", "rm -rf /", "sudo ls"] {
            let why = rig
                .run(&g, &call(command, Some("none")))
                .expect_err(command);
            assert_eq!(why, Rejection::InlineR0Only, "{mode:?} {command}");
        }
    }
    let mut g = gate(Mode::Observe, &[]);
    g.r0_only = true;
    let why = rig.run(&g, &call("uname -a", None)).expect_err("observe");
    assert_eq!(why, Rejection::ObserveMode);
    assert_eq!(rig.script.asked.load(Ordering::SeqCst), 0, "no card");
}

#[test]
fn inline_r0_only_refusal_is_audited_and_names_no_byte_sent() {
    let rig = Rig::new(vec![]);
    let mut g = gate(Mode::Auto, &[]);
    g.r0_only = true;
    let _ = rig.run(&g, &call("reboot", Some("none")));
    let types = rig.log.types();
    assert!(types.contains(&EventType::ActionProposed));
    assert_eq!(types.last(), Some(&EventType::ActionRejected));
    assert!(!types.contains(&EventType::ActionApproved));
}
