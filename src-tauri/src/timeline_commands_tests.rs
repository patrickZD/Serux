//! The timeline commands over a real session directory (DESIGN.md 3.1.21, AC-214).

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serux_store::session_dir;
use serux_store::testutil::TempDir;
use serux_store::timeline::{Filter, Source};
use serux_types::ids::DeviceId;

use super::Timelines;

fn session(home: &std::path::Path) -> (String, std::path::PathBuf) {
    let device = DeviceId::new("lab").expect("device");
    let dir = session_dir::create(home, &device, time::OffsetDateTime::now_utc()).expect("dir");
    (dir.name.to_string(), dir.path)
}

fn tx(ms: i64, text: &str) -> String {
    let ts = time::OffsetDateTime::from_unix_timestamp_nanos(
        (1_800_000_000_000i128 + i128::from(ms)) * 1_000_000,
    )
    .expect("ts")
    .format(&time::format_description::well_known::Rfc3339)
    .expect("fmt");
    format!("{{\"v\":1,\"ts\":\"{ts}\",\"dir\":\"tx\",\"kind\":\"data\",\"enc\":\"utf8\",\"data\":\"{text}\"}}
")
}

fn wait(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !ok() {
        assert!(Instant::now() < end, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_name_that_is_not_a_session_is_refused_and_a_page_needs_an_open_timeline() {
    let home = TempDir::new();
    let t = Timelines::default();
    assert_eq!(
        t.open(home.path(), "../x", |_| {}).unwrap_err().kind,
        "not_found"
    );
    assert_eq!(
        t.page("nope", &Filter::default(), 0, 10).unwrap_err().kind,
        "not_open"
    );
}

#[test]
fn it_indexes_in_the_background_announces_new_rows_and_writes_nothing() {
    let home = TempDir::new();
    let (name, dir) = session(home.path());
    let file = dir.join("conn-com-com3.jsonl");
    std::fs::write(&file, tx(0, "ls\\r")).expect("write");
    let before: Vec<_> = std::fs::read_dir(&dir)
        .expect("dir")
        .map(|e| e.expect("e").file_name())
        .collect();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let t = Timelines::default();
    let sink = seen.clone();
    t.open(home.path(), &name, move |total| {
        sink.lock().expect("lock").push(total)
    })
    .expect("open");
    wait("the first row", || {
        t.page(&name, &Filter::default(), 0, 10)
            .is_ok_and(|p| p.total == 1)
    });

    std::fs::OpenOptions::new()
        .append(true)
        .open(&file)
        .expect("open")
        .write_all(tx(2000, "id\\r").as_bytes())
        .expect("append");
    wait("the appended row is announced", || {
        seen.lock().expect("lock").contains(&2)
    });
    let page = t
        .page(
            &name,
            &Filter {
                sources: vec![Source::Input],
                ..Filter::default()
            },
            0,
            10,
        )
        .expect("page");
    assert_eq!(page.rows.len(), 2);

    t.close(&name);
    let after: Vec<_> = std::fs::read_dir(&dir)
        .expect("dir")
        .map(|e| e.expect("e").file_name())
        .collect();
    assert_eq!(before, after, "the timeline wrote no file");
}
