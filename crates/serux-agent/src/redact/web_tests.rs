//! The web tier (DESIGN.md 4.11, ADR-0044, AC-114): what may go into a search
//! query or a fetched address. Table-driven, one positive and one negative case
//! per category. Test names start with `redact_web_`.

use super::web::{DeviceIdentity, WebRedactError, WebRedactor};
use super::*;

const CANARY: &str = "S3cr3t-Canary-9f3a";

fn base(words: &[&str]) -> TextRedactor {
    TextRedactor::new(
        vec![Zeroizing::new(CANARY.to_owned())],
        RedactorConfig {
            custom_words: words.iter().map(|w| (*w).to_owned()).collect(),
            ..RedactorConfig::default()
        },
        CustomMap::new(),
    )
    .expect("valid")
}

fn device() -> DeviceIdentity {
    DeviceIdentity {
        hostname: Some("thor-lab-07".to_owned()),
        serial: Some("SN20260042".to_owned()),
    }
}

fn plain() -> WebRedactor {
    WebRedactor::new(base(&[]), None)
}

fn with_device() -> WebRedactor {
    WebRedactor::new(base(&[]), Some(device()))
}

/// The text of a query as sent, with nothing around it.
fn query(w: &WebRedactor, raw: &str) -> String {
    w.redact_query(raw)
        .unwrap_or_else(|e| panic!("{raw:?}: {e:?}"))
}

/// Words that follow every query in the category tests. A replaced address is a
/// large part of a short sentence, and a query that is mostly replaced is not
/// sent (tested on its own below); the tables are about what is replaced, so they
/// give it plenty of text around it.
const CONTEXT: &str = "and what does the kernel log say about the boot sequence here";

/// `query`, with `CONTEXT` after it and taken off again, so a test reads as the bare case.
fn ctx(w: &WebRedactor, raw: &str) -> String {
    let out = query(w, &format!("{raw} {CONTEXT}"));
    out.strip_suffix(&format!(" {CONTEXT}"))
        .unwrap_or_else(|| panic!("{raw:?}: the context was changed: {out:?}"))
        .to_owned()
}

fn table(w: &WebRedactor, cases: &[(&str, &str)]) {
    for (raw, want) in cases {
        assert_eq!(&ctx(w, raw), want, "input: {raw:?}");
    }
}

// --- private and link-local addresses ----------------------------------------

#[test]
fn redact_web_private_ipv4_is_replaced_and_public_is_kept() {
    table(
        &plain(),
        &[
            (
                "gateway 10.0.0.1 unreachable",
                "gateway <PRIVATE_IP> unreachable",
            ),
            ("host 172.16.0.1 down", "host <PRIVATE_IP> down"),
            ("host 172.31.255.255 down", "host <PRIVATE_IP> down"),
            ("host 192.168.1.1 down", "host <PRIVATE_IP> down"),
            ("link 169.254.10.20 local", "link <PRIVATE_IP> local"),
            (
                "a 10.0.0.1 and 192.168.0.2 b",
                "a <PRIVATE_IP> and <PRIVATE_IP> b",
            ),
            // Public addresses, edges of the private ranges, and what is not an address.
            ("dns 8.8.8.8 slow", "dns 8.8.8.8 slow"),
            ("site 93.184.216.34 up", "site 93.184.216.34 up"),
            (
                "range 172.15.0.1 and 172.32.0.1",
                "range 172.15.0.1 and 172.32.0.1",
            ),
            (
                "range 192.169.1.1 and 11.0.0.1",
                "range 192.169.1.1 and 11.0.0.1",
            ),
            ("version 10.2.1 released", "version 10.2.1 released"),
            ("five 10.0.0.1.5 groups", "five 10.0.0.1.5 groups"),
            (
                "loopback 127.0.0.1 is not listed",
                "loopback 127.0.0.1 is not listed",
            ),
            (
                "shared 100.64.0.1 is not listed",
                "shared 100.64.0.1 is not listed",
            ),
        ],
    );
}

#[test]
fn redact_web_an_address_is_found_next_to_punctuation_and_text_in_any_language() {
    table(
        &plain(),
        &[
            ("(10.0.0.1)", "(<PRIVATE_IP>)"),
            ("ip=192.168.1.5,port=22", "ip=<PRIVATE_IP>,port=22"),
            ("http://10.1.2.3:8080/path", "http://<PRIVATE_IP>:8080/path"),
            (
                "\u{67e5} 192.168.1.1 \u{7684}\u{7f51}\u{5173}",
                "\u{67e5} <PRIVATE_IP> \u{7684}\u{7f51}\u{5173}",
            ),
        ],
    );
}

#[test]
fn redact_web_private_ipv6_is_replaced_and_public_is_kept() {
    table(
        &plain(),
        &[
            ("addr fe80::1 scope", "addr <PRIVATE_IP> scope"),
            ("addr fc00::1 scope", "addr <PRIVATE_IP> scope"),
            ("addr fd12:3456:789a::1 scope", "addr <PRIVATE_IP> scope"),
            ("addr [fe80::dead:beef] scope", "addr [<PRIVATE_IP>] scope"),
            ("addr ::ffff:10.0.0.1 scope", "addr <PRIVATE_IP> scope"),
            (
                "addr 2606:4700:4700::1111 scope",
                "addr 2606:4700:4700::1111 scope",
            ),
            ("addr ::1 loopback", "addr ::1 loopback"),
            ("time 12:30:45 only", "time 12:30:45 only"),
        ],
    );
}

// --- MAC addresses -------------------------------------------------------------

#[test]
fn redact_web_mac_addresses_are_replaced_and_lookalikes_are_kept() {
    table(
        &plain(),
        &[
            ("nic aa:bb:cc:dd:ee:ff up", "nic <MAC> up"),
            ("nic AA-BB-CC-DD-EE-FF up", "nic <MAC> up"),
            ("nic aabb.ccdd.eeff up", "nic <MAC> up"),
            (
                "two 00:11:22:33:44:55 and 66:77:88:99:aa:bb",
                "two <MAC> and <MAC>",
            ),
            ("short aa:bb:cc is a prefix", "short aa:bb:cc is a prefix"),
            ("five 12:34:56:78:9a pairs", "five 12:34:56:78:9a pairs"),
            (
                "mixed aa:bb-cc:dd-ee:ff separators",
                "mixed aa:bb-cc:dd-ee:ff separators",
            ),
            (
                "seven aa:bb:cc:dd:ee:ff:00 pairs",
                "seven aa:bb:cc:dd:ee:ff:00 pairs",
            ),
        ],
    );
}

// --- the device's own names ------------------------------------------------------

#[test]
fn redact_web_the_devices_hostname_and_serial_are_replaced_whatever_their_case() {
    table(
        &with_device(),
        &[
            ("why does thor-lab-07 reboot", "why does <DEVICE_ID> reboot"),
            ("why does THOR-LAB-07 reboot", "why does <DEVICE_ID> reboot"),
            ("serial SN20260042 warranty", "serial <DEVICE_ID> warranty"),
            (
                "serial sn20260042, host thor-lab-07.",
                "serial <DEVICE_ID>, host <DEVICE_ID>.",
            ),
            // Part of a longer name is another name.
            ("xthor-lab-07y reboot", "xthor-lab-07y reboot"),
            ("thor-lab-070 reboot", "thor-lab-070 reboot"),
            ("other host thor-lab-08 fine", "other host thor-lab-08 fine"),
        ],
    );
}

#[test]
fn redact_web_without_a_device_there_are_no_device_names_to_replace() {
    table(
        &plain(),
        &[("why does thor-lab-07 reboot", "why does thor-lab-07 reboot")],
    );
}

#[test]
fn redact_web_a_device_without_a_serial_or_hostname_still_works() {
    let only_host = DeviceIdentity {
        hostname: Some("thor-lab-07".to_owned()),
        serial: None,
    };
    let blank = DeviceIdentity {
        hostname: Some("  ".to_owned()),
        serial: Some(String::new()),
    };

    let w = WebRedactor::new(base(&[]), Some(only_host));
    assert_eq!(
        ctx(&w, "thor-lab-07 SN20260042 boot loop"),
        "<DEVICE_ID> SN20260042 boot loop"
    );
    let w = WebRedactor::new(base(&[]), Some(blank));
    assert_eq!(ctx(&w, "plain words here"), "plain words here");
}

// --- customer and custom words ---------------------------------------------------

#[test]
fn redact_web_customer_and_custom_words_become_numbered_placeholders_that_stay_stable() {
    let w = WebRedactor::new(base(&["Acme Robotics", "Project Falcon"]), None);

    assert_eq!(
        ctx(&w, "acme robotics board hang and project falcon dmesg"),
        "<CUSTOM_1> board hang and <CUSTOM_2> dmesg"
    );
    assert_eq!(
        ctx(&w, "Project Falcon again, ACME ROBOTICS twice"),
        "<CUSTOM_2> again, <CUSTOM_1> twice"
    );
    assert_eq!(ctx(&w, "unrelated query words"), "unrelated query words");
}

// --- what is kept and what goes first --------------------------------------------

#[test]
fn redact_web_public_addresses_domains_ports_and_firmware_versions_are_kept() {
    let q = "docs.kernel.org 93.184.216.34:443 firmware v2.4.1-rc2 L4T 36.4.3 eth0 link down";

    assert_eq!(query(&with_device(), q), q);
}

#[test]
fn redact_web_the_ordinary_categories_run_first() {
    let w = with_device();

    assert_eq!(
        ctx(&w, &format!("login failed with {CANARY} on thor-lab-07")),
        "login failed with <REDACTED:credential> on <DEVICE_ID>"
    );
    assert_eq!(
        // A header's value runs to the end of its line, so it gets a line of its own.
        ctx(
            &w,
            "Authorization: Bearer abcdefghijklmnop
failed on 10.0.0.1"
        ),
        "Authorization: <REDACTED:auth_header>
failed on <PRIVATE_IP>"
    );
}

#[test]
fn redact_web_where_two_rules_meet_the_ordinary_one_names_the_placeholder() {
    // A credential that happens to be an address, and a URL password that is a
    // host name of the device: the ordinary category is the one that is written,
    // and the tier does not put its own name over it.
    let secret_ip = TextRedactor::new(
        vec![Zeroizing::new("10.9.8.7".to_owned())],
        RedactorConfig::default(),
        CustomMap::new(),
    )
    .expect("valid");
    let w = WebRedactor::new(secret_ip, None);
    assert_eq!(
        ctx(&w, "ssh to 10.9.8.7 failed"),
        "ssh to <REDACTED:credential> failed"
    );

    let w = WebRedactor::new(base(&[]), Some(device()));
    assert_eq!(
        ctx(&w, "open https://admin:thor-lab-07@x.test/ now"),
        "open https://admin:<REDACTED:url_password>@x.test/ now"
    );
}

#[test]
fn redact_web_none_of_the_canaries_gets_through() {
    let w = WebRedactor::new(base(&["Acme Robotics"]), Some(device()));
    let q = format!(
        "{CANARY} 10.20.30.40 fe80::1 aa:bb:cc:dd:ee:ff SN20260042 thor-lab-07 Acme Robotics \
         but keep 8.8.8.8 and docs.example.test and v2.4.1 and the words around          {CONTEXT} {CONTEXT}"
    );

    let got = query(&w, &q);

    for canary in [
        CANARY,
        "10.20.30.40",
        "fe80::1",
        "aa:bb:cc:dd:ee:ff",
        "SN20260042",
        "thor-lab-07",
        "Acme Robotics",
    ] {
        assert!(!got.contains(canary), "{canary}: {got}");
    }
    for kept in ["8.8.8.8", "docs.example.test", "v2.4.1", "the words around"] {
        assert!(got.contains(kept), "{kept}: {got}");
    }
}

// --- when nothing useful is left --------------------------------------------------

fn blocked(w: &WebRedactor, raw: &str) -> bool {
    matches!(w.redact_query(raw), Err(WebRedactError::Redacted))
}

#[test]
fn redact_web_more_than_half_replaced_is_not_sent_and_exactly_half_is() {
    let w = plain();

    // "10.0.0.1" is 8 characters.
    assert_eq!(
        query(&w, "10.0.0.1 abcdefgh"),
        "<PRIVATE_IP> abcdefgh",
        "8 of 16 is half"
    );
    assert!(blocked(&w, "10.0.0.1 abcdefg"), "8 of 15 is more than half");
    assert!(blocked(&w, "10.0.0.1"), "nothing but the address");
    assert!(
        blocked(&w, "aa:bb:cc:dd:ee:ff 10.0.0.1"),
        "only replaced text"
    );
}

#[test]
fn redact_web_fewer_than_three_characters_left_is_not_sent_and_three_is() {
    let w = WebRedactor::new(base(&["ab"]), None);

    assert!(
        blocked(&w, "ab cd"),
        "2 left, though only half was replaced"
    );
    assert_eq!(query(&w, "ab cde"), "<CUSTOM_1> cde", "3 left");
    assert!(blocked(&w, "ab"), "nothing left");
}

#[test]
fn redact_web_white_space_does_not_count_as_text_left() {
    let w = plain();

    assert!(
        blocked(&w, "10.0.0.1      a  b"),
        "two letters in a lot of space"
    );
    assert_eq!(
        query(&w, "10.0.0.1  a b c d e f g h"),
        "<PRIVATE_IP>  a b c d e f g h"
    );
}

#[test]
fn redact_web_a_query_where_nothing_was_replaced_is_never_blocked_for_being_short() {
    let w = plain();

    assert_eq!(query(&w, "go"), "go");
    assert_eq!(query(&w, "x"), "x");
}

#[test]
fn redact_web_characters_are_counted_not_bytes() {
    let w = plain();

    // 8 replaced characters, and 8 Chinese characters left: half, so it goes.
    assert_eq!(
        query(
            &w,
            "10.0.0.1 \u{4e2d}\u{6587}\u{67e5}\u{8be2}\u{7f51}\u{5173}\u{914d}\u{7f6e}"
        ),
        "<PRIVATE_IP> \u{4e2d}\u{6587}\u{67e5}\u{8be2}\u{7f51}\u{5173}\u{914d}\u{7f6e}"
    );
}

// --- an address to fetch: changed means not sent -------------------------------------

fn url(w: &WebRedactor, raw: &str) -> Result<String, WebRedactError> {
    w.redact_url(raw)
}

#[test]
fn redact_web_an_address_with_nothing_to_replace_goes_out_as_it_is() {
    let w = with_device();

    for raw in [
        "https://docs.example.test/guide?q=dtc#top",
        "https://docs.example.test:8443/a/b.html",
        "https://example.test/fw-1.2.3/release-notes",
        "http://93.184.216.34/page",
        "https://x.test/10.2.1/readme",
    ] {
        assert_eq!(url(&w, raw), Ok(raw.to_owned()), "{raw}");
    }
}

#[test]
fn redact_web_an_address_that_would_be_changed_is_not_sent_at_all() {
    let w = WebRedactor::new(base(&["acme"]), Some(device()));
    let secret = format!("https://x.test/?k={CANARY}");

    for raw in [
        "http://192.168.1.1/admin",
        "http://[fe80::1]/",
        "https://x.test/aa:bb:cc:dd:ee:ff",
        "https://x.test/acme/plan",
        "https://x.test/?h=thor-lab-07",
        "https://x.test/?s=SN20260042",
        "https://u:hunter2@x.test/",
        "https://x.test/?token=abcdef123456",
        secret.as_str(),
    ] {
        assert_eq!(url(&w, raw), Err(WebRedactError::UrlChanged), "{raw}");
    }
}

// --- when the redactor itself fails --------------------------------------------------

#[test]
fn redact_web_a_failing_redactor_sends_nothing_for_a_query_or_an_address() {
    let switch = FaultSwitch::new();
    let w = WebRedactor::new(base(&[]).with_fault(switch.clone()), None);
    assert_eq!(query(&w, "dtc overlay syntax"), "dtc overlay syntax");

    switch.set(true);

    assert_eq!(
        w.redact_query("dtc overlay syntax"),
        Err(WebRedactError::Failed)
    );
    assert_eq!(
        w.redact_url("https://x.test/a"),
        Err(WebRedactError::Failed)
    );
    switch.set(false);
    assert!(
        w.redact_query("dtc overlay syntax").is_ok(),
        "and recovers when it works again"
    );
}

// --- the model path is not touched ------------------------------------------------------

#[test]
fn redact_web_what_goes_to_the_model_endpoint_is_not_changed_by_this_tier() {
    // ADR-0014 and AC-18: network and device identifiers are working data there.
    let for_model = base(&["acme"]);
    let owned =
        format!("eth0 10.0.0.1 aa:bb:cc:dd:ee:ff thor-lab-07 SN20260042 fw 1.2.3 {CONTEXT}");
    let text = owned.as_str();

    let sent = for_model.redact(text).expect("redacts");
    let again = WebRedactor::new(base(&["acme"]), Some(device())).redact_query(text);

    assert_eq!(sent, text, "the model endpoint still gets them");
    assert!(again.is_ok_and(|q| q.contains("<PRIVATE_IP>") && q.contains("<MAC>")));
    // Building the web tier took the model redactor apart from nothing.
    assert_eq!(for_model.redact(text).expect("redacts"), text);
}
