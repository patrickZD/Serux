//! The `WebGate` decision table (DESIGN.md 4.9.14, AC-112, AC-116), one row per
//! case of the design's table, plus the cases around each row. Test names start
//! with `web_gate_`.

use super::gate::{decide, AskKind, Call, Consent, DenyReason, GateInput, Verdict};

fn search() -> Call {
    Call::Search {
        provider: "ds".to_owned(),
    }
}

fn fetch(host: &str) -> Call {
    Call::Fetch {
        url: format!("https://{host}/path"),
    }
}

/// A configuration with one enabled service `ds` and two allowed domains.
fn input(call: Call) -> GateInput {
    GateInput {
        call,
        enabled_providers: vec!["ds".to_owned()],
        allowed_domains: vec![
            "docs.example.test".to_owned(),
            "kernel.example.test".to_owned(),
        ],
        consent: Consent::Granted,
        allowed_this_turn: Vec::new(),
        denied_this_turn: Vec::new(),
        searches_used: 0,
        fetches_used: 0,
    }
}

// --- web_search --------------------------------------------------------------

#[test]
fn web_gate_a_search_with_consent_is_allowed() {
    assert_eq!(decide(&input(search())), Verdict::Allow);
}

#[test]
fn web_gate_the_first_search_with_a_service_asks_once() {
    let mut i = input(search());
    i.consent = Consent::NotAsked;

    assert_eq!(decide(&i), Verdict::Ask(AskKind::FirstUse));
}

#[test]
fn web_gate_a_search_the_person_refused_is_denied_without_asking_again() {
    let mut i = input(search());
    i.consent = Consent::Denied;

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::UserDenied));
}

#[test]
fn web_gate_a_search_with_no_service_enabled_is_disabled() {
    let mut i = input(search());
    i.enabled_providers.clear();

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Disabled));
}

#[test]
fn web_gate_a_search_on_a_service_that_is_not_enabled_is_disabled() {
    let i = input(Call::Search {
        provider: "brave".to_owned(),
    });

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Disabled));
}

#[test]
fn web_gate_disabled_wins_over_a_missing_consent() {
    // Nothing to consent to: the card would name a service that is off.
    let mut i = input(search());
    i.enabled_providers.clear();
    i.consent = Consent::NotAsked;

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Disabled));
}

// --- web_fetch ---------------------------------------------------------------

#[test]
fn web_gate_a_fetch_on_an_allowed_domain_is_allowed() {
    assert_eq!(decide(&input(fetch("docs.example.test"))), Verdict::Allow);
}

#[test]
fn web_gate_a_fetch_on_another_domain_asks_about_that_domain() {
    assert_eq!(
        decide(&input(fetch("wiki.example.test"))),
        Verdict::Ask(AskKind::Domain {
            domain: "wiki.example.test".to_owned()
        })
    );
}

#[test]
fn web_gate_an_allowed_domain_does_not_cover_its_subdomains_or_its_parent() {
    for host in [
        "sub.docs.example.test",
        "example.test",
        "docs.example.test.evil.test",
    ] {
        assert!(
            matches!(
                decide(&input(fetch(host))),
                Verdict::Ask(AskKind::Domain { .. })
            ),
            "{host}"
        );
    }
}

#[test]
fn web_gate_the_domain_is_compared_without_case_a_trailing_dot_or_a_port() {
    for url in [
        "https://DOCS.Example.Test/a",
        "https://docs.example.test./a",
        "https://docs.example.test:8443/a",
        "http://docs.example.test/a",
    ] {
        let i = input(Call::Fetch {
            url: url.to_owned(),
        });

        assert_eq!(decide(&i), Verdict::Allow, "{url}");
    }
}

#[test]
fn web_gate_a_domain_allowed_once_this_turn_is_allowed_for_the_rest_of_it() {
    let mut i = input(fetch("wiki.example.test"));
    i.allowed_this_turn = vec!["wiki.example.test".to_owned()];

    assert_eq!(decide(&i), Verdict::Allow);
}

#[test]
fn web_gate_a_domain_refused_this_turn_is_not_asked_about_again() {
    let mut i = input(fetch("wiki.example.test"));
    i.denied_this_turn = vec!["wiki.example.test".to_owned()];

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::UserDenied));
}

#[test]
fn web_gate_a_refusal_this_turn_beats_an_allowed_domain_list_entry_of_the_same_turn() {
    // Asked, refused, then the model tries again with a different spelling.
    let mut i = input(fetch("WIKI.example.test."));
    i.denied_this_turn = vec!["wiki.example.test".to_owned()];

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::UserDenied));
}

#[test]
fn web_gate_a_fetch_with_no_service_enabled_is_disabled() {
    // The tools are only offered with a service enabled; a model that calls one
    // anyway gets `Disabled`, not a question.
    let mut i = input(fetch("docs.example.test"));
    i.enabled_providers.clear();

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Disabled));
}

// --- addresses that are never asked about --------------------------------------

#[test]
fn web_gate_a_url_that_is_not_plain_http_or_https_is_invalid_and_not_asked_about() {
    for url in [
        "ftp://docs.example.test/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://user:pw@docs.example.test/",
        "https://user@docs.example.test/",
        "not a url",
        "",
    ] {
        let i = input(Call::Fetch {
            url: url.to_owned(),
        });

        assert_eq!(decide(&i), Verdict::Deny(DenyReason::Invalid), "{url:?}");
    }
}

#[test]
fn web_gate_a_url_longer_than_the_limit_is_invalid() {
    let url = format!("https://docs.example.test/{}", "a".repeat(2048));

    assert_eq!(
        decide(&input(Call::Fetch { url })),
        Verdict::Deny(DenyReason::Invalid)
    );
}

#[test]
fn web_gate_a_url_on_loopback_a_private_or_a_link_local_address_is_denied_and_not_asked_about() {
    for host in [
        "127.0.0.1",
        "localhost",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "[::1]",
        "[fe80::1]",
        "[fd00::1]",
        "[::ffff:10.0.0.1]",
        "0.0.0.0",
    ] {
        let i = input(fetch(host));

        assert_eq!(decide(&i), Verdict::Deny(DenyReason::Private), "{host}");
    }
}

#[test]
fn web_gate_a_private_address_is_denied_even_when_it_is_on_the_allowed_list() {
    // `allowed_domains` holds names only; an address in it opens nothing.
    let mut i = input(fetch("10.0.0.1"));
    i.allowed_domains.push("10.0.0.1".to_owned());
    i.allowed_this_turn.push("10.0.0.1".to_owned());

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Private));
}

#[test]
fn web_gate_a_public_address_written_as_an_address_is_asked_about_like_a_name() {
    assert_eq!(
        decide(&input(fetch("93.184.216.34"))),
        Verdict::Ask(AskKind::Domain {
            domain: "93.184.216.34".to_owned()
        })
    );
}

// --- the turn's quota ------------------------------------------------------------

#[test]
fn web_gate_searches_past_the_turn_quota_are_denied() {
    let mut i = input(search());
    i.searches_used = 5;
    assert_eq!(decide(&i), Verdict::Allow, "the sixth is still allowed");

    i.searches_used = 6;
    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Quota));
}

#[test]
fn web_gate_fetches_past_the_turn_quota_are_denied() {
    let mut i = input(fetch("docs.example.test"));
    i.fetches_used = 7;
    assert_eq!(decide(&i), Verdict::Allow, "the eighth is still allowed");

    i.fetches_used = 8;
    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Quota));
}

#[test]
fn web_gate_the_two_quotas_are_counted_apart() {
    let mut i = input(fetch("docs.example.test"));
    i.searches_used = 99;
    assert_eq!(decide(&i), Verdict::Allow);

    let mut i = input(search());
    i.fetches_used = 99;
    assert_eq!(decide(&i), Verdict::Allow);
}

#[test]
fn web_gate_the_quota_is_checked_before_anyone_is_asked() {
    // A question the answer to which cannot be used is not worth asking.
    let mut i = input(fetch("wiki.example.test"));
    i.fetches_used = 8;
    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Quota));

    let mut i = input(search());
    i.consent = Consent::NotAsked;
    i.searches_used = 6;
    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Quota));
}

#[test]
fn web_gate_an_invalid_url_is_invalid_even_past_the_quota() {
    // The reason the model can fix comes first.
    let mut i = input(Call::Fetch {
        url: "ftp://x.example.test/".to_owned(),
    });
    i.fetches_used = 8;

    assert_eq!(decide(&i), Verdict::Deny(DenyReason::Invalid));
}

// --- what the gate never looks at ---------------------------------------------------

#[test]
fn web_gate_the_same_input_always_gives_the_same_verdict() {
    let i = input(fetch("wiki.example.test"));

    let first = decide(&i);
    for _ in 0..100 {
        assert_eq!(decide(&i), first);
    }
}
