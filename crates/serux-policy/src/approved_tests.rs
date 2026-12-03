//! Tests of `Approved` and the approval book (T125, AC-161): permission cannot be
//! forged, a token works once and only for its own action, and a changed
//! situation or a riskier edit is decided again.

use serux_types::permission::{Mode, RuleDecision, RuleLayer};
use serux_types::risk::Risk::{R0, R1, R2};

use crate::{
    AiAction, ApprovalBook, ApprovalError, Approver, ConsoleAccepts, Context, DenyReason, Nonce,
    Outcome, PendingCard, Rule, Source,
};

fn ctx<'a>(mode: Mode, rules: &'a [Rule]) -> Context<'a> {
    Context {
        mode,
        console: ConsoleAccepts::Yes,
        console_kind: crate::LINUX_SHELL,
        rules,
        profile: &[],
    }
}

fn action(id: &str, command: &str) -> AiAction {
    AiAction {
        id: id.to_owned(),
        connection: "com:thor".to_owned(),
        command: command.to_owned(),
    }
}

/// A fixed token for a test: the byte repeated.
fn nonce(byte: u8) -> Nonce {
    Nonce::from_random([byte; 16])
}

fn deny_rule(pattern: &str) -> Rule {
    Rule {
        id: "deny".to_owned(),
        decision: RuleDecision::Deny,
        console: None,
        pattern: pattern.to_owned(),
        note: String::new(),
        layer: RuleLayer::User,
    }
}

/// Submit and expect a card.
fn held(book: &mut ApprovalBook, id: &str, command: &str, mode: Mode, byte: u8) -> PendingCard {
    let (_, outcome) = book
        .submit(
            action(id, command),
            Source::Ai,
            &ctx(mode, &[]),
            nonce(byte),
        )
        .expect("submit");
    match outcome {
        Outcome::Pending(card) => card,
        other => panic!("{command}: wanted a card, got {other:?}"),
    }
}

// --- who is approved without asking ---------------------------------------------

#[test]
fn an_action_the_decision_allows_is_approved_by_policy() {
    let mut book = ApprovalBook::new();
    let (decision, outcome) = book
        .submit(
            action("a1", "ls /tmp"),
            Source::Ai,
            &ctx(Mode::Ask, &[]),
            nonce(1),
        )
        .expect("submit");
    let Outcome::Approved(approved) = outcome else {
        panic!("a read should be approved");
    };
    assert_eq!(decision.risk, R0);
    assert_eq!(approved.approver(), Approver::Policy);
    assert_eq!(approved.risk(), R0);
    assert!(!approved.was_edited());
    assert_eq!(approved.action().command, "ls /tmp");
    assert!(!book.is_pending("a1"));
}

#[test]
fn a_refused_action_gets_no_permission_and_no_card() {
    let mut book = ApprovalBook::new();
    for (command, mode, why) in [
        ("rm -rf /", Mode::Ask, DenyReason::Forbidden),
        ("ls", Mode::Observe, DenyReason::ObserveMode),
    ] {
        let (_, outcome) = book
            .submit(action("a", command), Source::Ai, &ctx(mode, &[]), nonce(2))
            .expect("submit");
        assert!(
            matches!(outcome, Outcome::Denied(ref got) if *got == why),
            "{command}: {outcome:?}"
        );
        assert!(!book.is_pending("a"));
    }
}

#[test]
fn what_needs_a_person_is_held_with_a_token_and_the_level_it_asks_at() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 3);
    assert_eq!(card.risk, R1);
    assert!(!card.strong);
    assert_eq!(card.nonce.as_str(), "03".repeat(16));

    let strong = held(&mut book, "a2", "reboot", Mode::Ask, 4);
    assert_eq!(strong.risk, R2);
    assert!(strong.strong);
    assert!(book.is_pending("a1") && book.is_pending("a2"));
}

// --- the token ------------------------------------------------------------------

#[test]
fn the_right_token_approves_once_and_then_is_worthless() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 5);

    let approved = book
        .redeem("a1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.approver(), Approver::Person);
    assert_eq!(approved.action().id, "a1");

    // The same token again is refused: the action is no longer pending.
    assert_eq!(
        book.redeem("a1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::UnknownAction
    );
}

#[test]
fn a_made_up_token_is_refused_and_does_not_use_up_the_right_one() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 6);

    for guess in [
        "",
        "0",
        &"00".repeat(16),
        &"06".repeat(15),
        &"06".repeat(17),
        "../../etc/passwd",
    ] {
        assert_eq!(
            book.redeem("a1", guess, false, &ctx(Mode::Ask, &[]))
                .unwrap_err(),
            ApprovalError::BadNonce,
            "{guess:?}"
        );
    }
    assert!(book.is_pending("a1"));
    assert!(book
        .redeem("a1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
        .is_ok());
}

#[test]
fn the_token_of_another_action_does_not_approve_this_one() {
    let mut book = ApprovalBook::new();
    let first = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 7);
    let second = held(&mut book, "a2", "touch /tmp/y", Mode::Ask, 8);

    assert_eq!(
        book.redeem("a1", second.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::BadNonce
    );
    assert_eq!(
        book.redeem("a2", first.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::BadNonce
    );
}

#[test]
fn an_action_that_was_never_proposed_cannot_be_approved() {
    let mut book = ApprovalBook::new();
    assert_eq!(
        book.redeem("ghost", &"09".repeat(16), true, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::UnknownAction
    );
}

#[test]
fn two_pending_actions_cannot_share_a_token() {
    let mut book = ApprovalBook::new();
    held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 10);
    let again = book.submit(
        action("a2", "touch /tmp/y"),
        Source::Ai,
        &ctx(Mode::Ask, &[]),
        nonce(10),
    );
    assert_eq!(again.unwrap_err(), ApprovalError::NonceInUse);
    assert!(!book.is_pending("a2"));
}

#[test]
fn a_token_does_not_show_itself_in_debug_output() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 11);
    let shown = format!("{:?}", card.nonce);
    assert!(!shown.contains(&"0b".repeat(4)), "{shown}");
}

// --- the acknowledgement of R2 ----------------------------------------------------

#[test]
fn an_r2_action_needs_the_acknowledgement_and_keeps_waiting_without_it() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "reboot", Mode::Ask, 12);

    assert_eq!(
        book.redeem("a1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::NeedsAcknowledgement
    );
    assert!(
        book.is_pending("a1"),
        "a missing tick must not use up the token"
    );

    let approved = book
        .redeem("a1", card.nonce.as_str(), true, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.risk(), R2);
}

#[test]
fn no_mode_lets_an_r2_action_through_without_a_person() {
    for mode in [Mode::Ask, Mode::Auto] {
        let mut book = ApprovalBook::new();
        let (_, outcome) = book
            .submit(
                action("a", "reboot"),
                Source::Ai,
                &ctx(mode, &[]),
                nonce(13),
            )
            .expect("submit");
        assert!(
            matches!(outcome, Outcome::Pending(ref c) if c.strong),
            "{mode:?}: {outcome:?}"
        );
    }
}

// --- decided again ------------------------------------------------------------------

#[test]
fn a_card_shown_before_observe_mode_or_a_deny_rule_can_no_longer_be_approved() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 14);
    // The model's action stays the model's: waiting does not turn it into a click.
    let err = book
        .redeem("a1", card.nonce.as_str(), false, &ctx(Mode::Observe, &[]))
        .unwrap_err();
    assert_eq!(err, ApprovalError::Denied(DenyReason::ObserveMode));
    assert!(!book.is_pending("a1"));

    let card = held(&mut book, "a2", "touch /tmp/x", Mode::Ask, 15);
    let rules = [deny_rule("touch *")];
    let err = book
        .redeem("a2", card.nonce.as_str(), false, &ctx(Mode::Ask, &rules))
        .unwrap_err();
    assert_eq!(
        err,
        ApprovalError::Denied(DenyReason::Rule("deny".to_owned()))
    );
    assert!(!book.is_pending("a2"));
}

// --- editing -------------------------------------------------------------------------

#[test]
fn an_edit_to_something_as_safe_is_approved_with_the_new_text() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 16);

    let approved = book
        .redeem_edited(
            "a1",
            card.nonce.as_str(),
            "touch /tmp/y",
            false,
            &ctx(Mode::Ask, &[]),
            nonce(17),
        )
        .expect("approved");

    assert!(approved.was_edited());
    assert_eq!(approved.action().command, "touch /tmp/y");
    assert!(!book.is_pending("a1"));
}

#[test]
fn an_edit_that_raises_the_level_to_r2_is_not_approved_and_asks_again_with_a_new_token() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 18);

    let err = book
        .redeem_edited(
            "a1",
            card.nonce.as_str(),
            "reboot",
            true,
            &ctx(Mode::Ask, &[]),
            nonce(19),
        )
        .unwrap_err();
    let ApprovalError::Reconfirm(again) = err else {
        panic!("wanted a new card, got {err:?}");
    };
    assert_eq!(again.action.command, "reboot");
    assert_eq!(again.risk, R2);
    assert!(again.strong);
    assert_ne!(again.nonce, card.nonce);

    // The old token no longer works, even with the tick; the new one does.
    assert_eq!(
        book.redeem("a1", card.nonce.as_str(), true, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::BadNonce
    );
    let approved = book
        .redeem("a1", again.nonce.as_str(), true, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.action().command, "reboot");
}

#[test]
fn an_edit_that_is_forbidden_is_refused_and_ends_the_action() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 20);
    let err = book
        .redeem_edited(
            "a1",
            card.nonce.as_str(),
            "rm -rf /",
            true,
            &ctx(Mode::Ask, &[]),
            nonce(21),
        )
        .unwrap_err();
    assert_eq!(err, ApprovalError::Denied(DenyReason::Forbidden));
    assert!(!book.is_pending("a1"));
}

#[test]
fn an_edit_needs_the_right_token_like_any_approval() {
    let mut book = ApprovalBook::new();
    held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 22);
    let err = book
        .redeem_edited(
            "a1",
            &"99".repeat(16),
            "touch /tmp/y",
            false,
            &ctx(Mode::Ask, &[]),
            nonce(23),
        )
        .unwrap_err();
    assert_eq!(err, ApprovalError::BadNonce);
    assert!(book.is_pending("a1"));
}

#[test]
fn an_edit_of_an_r2_action_still_needs_the_tick() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "reboot", Mode::Ask, 24);
    let err = book
        .redeem_edited(
            "a1",
            card.nonce.as_str(),
            "shutdown -h now",
            false,
            &ctx(Mode::Ask, &[]),
            nonce(25),
        )
        .unwrap_err();
    assert_eq!(err, ApprovalError::NeedsAcknowledgement);
    assert!(book.is_pending("a1"));
}

// --- stop ----------------------------------------------------------------------------

#[test]
fn stopping_cancels_every_pending_action_and_their_tokens_stop_working() {
    let mut book = ApprovalBook::new();
    let a = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 26);
    let b = held(&mut book, "a2", "reboot", Mode::Ask, 27);

    assert_eq!(book.cancel_all(), vec!["a1".to_owned(), "a2".to_owned()]);

    for (id, card) in [("a1", a), ("a2", b)] {
        assert_eq!(
            book.redeem(id, card.nonce.as_str(), true, &ctx(Mode::Ask, &[]))
                .unwrap_err(),
            ApprovalError::UnknownAction
        );
    }
    assert!(book.cancel_all().is_empty());
}

#[test]
fn one_action_can_be_cancelled_on_its_own() {
    let mut book = ApprovalBook::new();
    held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 28);
    assert!(book.cancel("a1"));
    assert!(!book.cancel("a1"));
}

#[test]
fn proposing_an_action_id_again_replaces_it_and_the_old_token_stops_working() {
    let mut book = ApprovalBook::new();
    let old = held(&mut book, "a1", "touch /tmp/x", Mode::Ask, 29);
    let new = held(&mut book, "a1", "touch /tmp/y", Mode::Ask, 30);

    assert_eq!(
        book.redeem("a1", old.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
            .unwrap_err(),
        ApprovalError::BadNonce
    );
    let approved = book
        .redeem("a1", new.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.action().command, "touch /tmp/y");
}

// --- actions whose level is already known (keys) ---------------------------------

fn fixed(
    book: &mut ApprovalBook,
    risk: serux_types::risk::Risk,
    mode: Mode,
    rules: &[Rule],
    byte: u8,
) -> Outcome {
    let (_, outcome) = book
        .submit_fixed(
            action("k1", "ctrl_c"),
            risk,
            Source::Ai,
            &ctx(mode, rules),
            nonce(byte),
        )
        .expect("submit");
    outcome
}

#[test]
fn a_fixed_level_goes_through_the_same_matrix_as_a_command() {
    use serux_types::risk::Risk::{R3, U};
    let mut book = ApprovalBook::new();
    assert!(matches!(
        fixed(&mut book, R0, Mode::Ask, &[], 40),
        Outcome::Approved(_)
    ));
    assert!(matches!(
        fixed(&mut book, R1, Mode::Ask, &[], 41),
        Outcome::Pending(_)
    ));
    assert!(matches!(
        fixed(&mut book, R1, Mode::Auto, &[], 42),
        Outcome::Approved(_)
    ));
    assert!(matches!(
        fixed(&mut book, U, Mode::Auto, &[], 43),
        Outcome::Approved(_)
    ));
    assert!(matches!(
        fixed(&mut book, R3, Mode::Auto, &[], 44),
        Outcome::Denied(DenyReason::Forbidden)
    ));
    assert!(matches!(
        fixed(&mut book, R0, Mode::Observe, &[], 45),
        Outcome::Denied(DenyReason::ObserveMode)
    ));
    match fixed(&mut book, R2, Mode::Auto, &[], 46) {
        Outcome::Pending(card) => assert!(card.strong, "no mode skips R2"),
        other => panic!("wanted a strong card, got {other:?}"),
    }
}

#[test]
fn rules_are_about_command_lines_and_do_not_apply_to_keys() {
    // The text of the action is `ctrl_c`; a rule that matches it as a command
    // must not deny a key.
    let rules = [deny_rule("ctrl_c")];
    let mut book = ApprovalBook::new();
    assert!(matches!(
        fixed(&mut book, R0, Mode::Ask, &rules, 47),
        Outcome::Approved(_)
    ));
}

#[test]
fn a_fixed_action_is_approved_at_its_level_and_decided_again_on_redeeming() {
    let mut book = ApprovalBook::new();
    let Outcome::Pending(card) = fixed(&mut book, R1, Mode::Ask, &[], 48) else {
        panic!("wanted a card");
    };
    // The mode changed to observe while the card was open.
    let err = book
        .redeem("k1", card.nonce.as_str(), false, &ctx(Mode::Observe, &[]))
        .unwrap_err();
    assert_eq!(err, ApprovalError::Denied(DenyReason::ObserveMode));

    let Outcome::Pending(card) = fixed(&mut book, R1, Mode::Ask, &[], 49) else {
        panic!("wanted a card");
    };
    let approved = book
        .redeem("k1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.risk(), R1);
    assert_eq!(approved.approver(), Approver::Person);
}

#[test]
fn a_fixed_action_cannot_be_edited_into_a_command() {
    let mut book = ApprovalBook::new();
    let Outcome::Pending(card) = fixed(&mut book, R1, Mode::Ask, &[], 50) else {
        panic!("wanted a card");
    };
    let err = book
        .redeem_edited(
            "k1",
            card.nonce.as_str(),
            "reboot",
            true,
            &ctx(Mode::Ask, &[]),
            nonce(51),
        )
        .unwrap_err();
    assert_eq!(err, ApprovalError::NotEditable);
    // Still pending, and the command text was not replaced.
    assert!(book.is_pending("k1"));
    let approved = book
        .redeem("k1", card.nonce.as_str(), false, &ctx(Mode::Ask, &[]))
        .expect("approved");
    assert_eq!(approved.action().command, "ctrl_c");
}

// --- the click on a suggestion (ADR-0042) ----------------------------------------

fn submit_as(source: Source, command: &str, mode: Mode) -> Outcome {
    let mut book = ApprovalBook::new();
    book.submit(action("a", command), source, &ctx(mode, &[]), nonce(1))
        .expect("submit")
        .1
}

#[test]
fn a_click_on_a_read_is_approved_by_the_person_and_remembers_its_source() {
    for mode in [Mode::Observe, Mode::Ask, Mode::Auto] {
        match submit_as(Source::UserClickedSuggestion, "ls /tmp", mode) {
            Outcome::Approved(a) => {
                assert_eq!(a.approver(), Approver::Person, "{mode:?}");
                assert_eq!(a.source(), Source::UserClickedSuggestion);
            }
            other => panic!("{mode:?}: {other:?}"),
        }
    }
}

#[test]
fn the_model_asking_for_the_same_read_is_still_approved_by_policy() {
    match submit_as(Source::Ai, "ls /tmp", Mode::Ask) {
        Outcome::Approved(a) => {
            assert_eq!(a.approver(), Approver::Policy);
            assert_eq!(a.source(), Source::Ai);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_redeemed_click_keeps_its_source_and_r2_still_needs_the_tick() {
    let c = ctx(Mode::Observe, &[]);
    let mut book = ApprovalBook::new();
    let card = match book
        .submit(
            action("a", "reboot"),
            Source::UserClickedSuggestion,
            &c,
            nonce(2),
        )
        .expect("submit")
        .1
    {
        Outcome::Pending(card) => card,
        other => panic!("{other:?}"),
    };
    assert!(card.strong);
    assert!(matches!(
        book.redeem("a", card.nonce.as_str(), false, &c),
        Err(ApprovalError::NeedsAcknowledgement)
    ));
    let approved = book
        .redeem("a", card.nonce.as_str(), true, &c)
        .expect("redeem");
    assert_eq!(approved.source(), Source::UserClickedSuggestion);
}

// T180, AC-218: a card held under `ask` is released by the switch to `auto`. The
// decision is made again at the mode now in force, and only an `Allow` goes.
#[test]
fn a_switch_to_auto_releases_an_r1_card_as_the_mode_switch() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/a", Mode::Ask, 1);
    let approved = book
        .redeem_released("a1", card.nonce.as_str(), &ctx(Mode::Auto, &[]))
        .expect("released");
    assert_eq!(approved.approver(), Approver::ModeSwitch);
    assert_eq!(approved.risk(), R1);
    // The token is used up.
    assert_eq!(
        book.redeem_released("a1", card.nonce.as_str(), &ctx(Mode::Auto, &[]))
            .unwrap_err(),
        ApprovalError::UnknownAction
    );
}

#[test]
fn a_release_never_lets_an_r2_card_go() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "systemctl enable foo", Mode::Ask, 1);
    let err = book
        .redeem_released("a1", card.nonce.as_str(), &ctx(Mode::Auto, &[]))
        .unwrap_err();
    assert_eq!(err, ApprovalError::NotReleasable);
    assert!(book.is_pending("a1"));
}

#[test]
fn a_release_is_refused_where_the_mode_now_refuses_and_with_a_wrong_token() {
    let mut book = ApprovalBook::new();
    let card = held(&mut book, "a1", "touch /tmp/a", Mode::Ask, 1);
    assert_eq!(
        book.redeem_released("a1", "wrong", &ctx(Mode::Auto, &[]))
            .unwrap_err(),
        ApprovalError::BadNonce
    );
    let err = book
        .redeem_released("a1", card.nonce.as_str(), &ctx(Mode::Observe, &[]))
        .unwrap_err();
    assert!(matches!(
        err,
        ApprovalError::Denied(DenyReason::ObserveMode)
    ));
    assert!(!book.is_pending("a1"));
}
