//! AC-236: the update check against a local test server (DESIGN.md 4.18.3, ADR-0073).
//! The server speaks plain http on 127.0.0.1; the key pair behind `test.pub` was made once
//! for these fixtures and its private half was thrown away, so only the signature of
//! `payload.bin` is checked in.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

use serux_app::update::{run_check, Outcome};

const PUBKEY: &str = include_str!("fixtures/update/test.pub");
const SIGNATURE: &str = include_str!("fixtures/update/payload.bin.sig");
const TARGET: &str = "windows-x86_64";

/// One canned answer per connection; the server stops after `answers.len()` requests.
enum Answer {
    Body(u16, String),
    /// Accept the request and say nothing until the client gives up.
    Silent,
}

fn serve(answers: Vec<Answer>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((mut conn, _)) = listener.accept() else {
                return;
            };
            let mut buf = [0u8; 2048];
            let _ = conn.read(&mut buf);
            match answer {
                Answer::Body(status, body) => {
                    let reply = format!(
                        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = conn.write_all(reply.as_bytes());
                }
                Answer::Silent => std::thread::sleep(Duration::from_secs(30)),
            }
        }
    });
    base
}

fn manifest(version: &str, platform: &str, signature: &str) -> String {
    format!(
        r#"{{"version":"{version}","notes":"n","pub_date":"2026-12-17T00:00:00Z","platforms":{{"{platform}":{{"signature":"{signature}","url":"https://github.com/x/y/releases/download/v/s.exe"}}}}}}"#
    )
}

fn good(version: &str) -> Answer {
    Answer::Body(200, manifest(version, TARGET, SIGNATURE.trim()))
}

/// Run one check against `base`. The mock app carries the updater plugin with the test key.
fn check(base: &str) -> Result<Option<tauri_plugin_updater::Update>, Outcome> {
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert(
        "updater".to_owned(),
        serde_json::json!({
            "pubkey": PUBKEY.trim(),
            "endpoints": ["http://127.0.0.1:1/latest.json"],
            "dangerousInsecureTransportProtocol": true,
        }),
    );
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("app");
    let url = format!("{base}/latest.json").parse().expect("url");
    let builder = app
        .updater_builder()
        .endpoints(vec![url])
        .expect("endpoint")
        .target(TARGET);
    tauri::async_runtime::block_on(run_check(builder))
}

#[test]
fn a_newer_signed_release_is_found() {
    let base = serve(vec![good("99.0.0")]);
    let update = check(&base).expect("check").expect("an update");
    assert_eq!(update.version, "99.0.0");
}

#[test]
fn the_same_or_an_older_version_is_not_offered() {
    let base = serve(vec![good("0.0.1")]);
    assert!(check(&base).expect("check").is_none());
}

#[test]
fn a_broken_manifest_fails_quietly() {
    let base = serve(vec![Answer::Body(200, "{not json".to_owned())]);
    assert_eq!(check(&base).err(), Some(Outcome::Failed));
}

#[test]
fn http_404_and_500_fail_quietly() {
    for status in [404, 500] {
        let base = serve(vec![Answer::Body(status, String::new())]);
        assert_eq!(check(&base).err(), Some(Outcome::Failed), "status {status}");
    }
}

#[test]
fn a_manifest_without_this_platform_fails_quietly() {
    let base = serve(vec![Answer::Body(
        200,
        manifest("99.0.0", "linux-x86_64", SIGNATURE.trim()),
    )]);
    assert_eq!(check(&base).err(), Some(Outcome::Failed));
}

#[test]
fn a_server_that_never_answers_ends_by_the_timeout() {
    let base = serve(vec![Answer::Silent]);
    let started = std::time::Instant::now();
    assert_eq!(check(&base).err(), Some(Outcome::Failed));
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn the_signature_of_another_file_is_rejected_when_the_payload_is_verified() {
    let base = serve(vec![good("99.0.0")]);
    let update = check(&base).expect("check").expect("an update");
    // The right bytes pass, any other bytes do not (the signature is the plugin's to check).
    assert!(update.verify(b"serux-test-payload").is_ok());
    assert!(update.verify(b"tampered").is_err());
}
