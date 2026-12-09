use std::path::PathBuf;

use super::*;
use crate::testutil::TempDir;

/// An owner key as a tab key looks.
const OWNER: &str = "ssh:10-0-0-1";

fn file(dir: &TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("write");
    path
}

/// `n` lines `line 1 ...`, a few MiB for a large `n`, made in the test.
fn numbered(n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 1..=n {
        out.extend_from_slice(format!("line {i} some payload text to take room\n").as_bytes());
    }
    out
}

fn attach(dir: &TempDir, name: &str, bytes: &[u8]) -> (AttachRegistry, Info) {
    let reg = AttachRegistry::new();
    let info = reg
        .register(&file(dir, name, bytes), OWNER)
        .expect("registered");
    (reg, info)
}

#[test]
fn attach_registers_a_text_file_with_name_size_lines_and_head() {
    let dir = TempDir::new();
    let (_, info) = attach(&dir, "boot.log", b"one\ntwo\nthree\n");
    assert_eq!(info.name, "boot.log");
    assert_eq!(info.size, 14);
    assert_eq!(info.lines, 3);
    assert_eq!(info.head, vec!["one", "two", "three"]);
}

#[test]
fn attach_a_last_line_without_a_line_feed_counts() {
    let dir = TempDir::new();
    let (_, info) = attach(&dir, "a.txt", b"one\ntwo");
    assert_eq!(info.lines, 2);
    assert_eq!(info.head, vec!["one", "two"]);
}

#[test]
fn attach_the_token_is_long_and_two_files_get_different_ones() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let a = reg.register(&file(&dir, "a.txt", b"x\n"), OWNER).unwrap();
    let b = reg.register(&file(&dir, "a.txt", b"x\n"), OWNER).unwrap();
    assert_eq!(a.token.len(), 32);
    assert!(a.token.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(a.token, b.token);
}

#[test]
fn attach_the_info_has_no_path() {
    let dir = TempDir::new();
    let (_, info) = attach(&dir, "a.txt", b"x\n");
    let shown = format!("{info:?}");
    let root = dir.path().to_string_lossy().to_string();
    assert!(!shown.contains(&root), "{shown}");
}

#[test]
fn attach_the_name_is_a_base_name_without_control_characters_and_cut() {
    assert_eq!(base_name(Path::new("dir/a\u{7}b.log")), "ab.log");
    assert_eq!(
        base_name(Path::new(&"n".repeat(300))).chars().count(),
        MAX_NAME_CHARS
    );
    assert_eq!(base_name(Path::new("")), "file");
}

#[test]
fn attach_refuses_a_directory_a_missing_path_and_an_empty_file() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    assert_eq!(reg.register(dir.path(), OWNER), Err(AttachError::Directory));
    assert_eq!(
        reg.register(&dir.path().join("none.txt"), OWNER),
        Err(AttachError::Unreadable)
    );
    assert_eq!(
        reg.register(&file(&dir, "e.txt", b""), OWNER),
        Err(AttachError::Empty)
    );
}

#[test]
fn attach_refuses_a_nul_byte_in_the_first_64_kib_as_binary() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let mut bytes = b"text then ".to_vec();
    bytes.push(0);
    assert_eq!(
        reg.register(&file(&dir, "b.bin", &bytes), OWNER),
        Err(AttachError::Binary)
    );
}

#[test]
fn attach_a_nul_byte_after_the_first_64_kib_does_not_refuse() {
    let dir = TempDir::new();
    let mut bytes = vec![b'a'; SNIFF_BYTES];
    bytes.extend_from_slice(b"\n\0 later\n");
    let reg = AttachRegistry::new();
    assert!(reg.register(&file(&dir, "late.log", &bytes), OWNER).is_ok());
}

#[test]
fn attach_refuses_image_files_by_their_first_bytes() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let heads: [&[u8]; 5] = [
        b"\x89PNG\r\n\x1a\n\0\0\0",
        b"\xff\xd8\xff\xe0\0\x10JFIF",
        b"GIF89a\x01\0\x01\0",
        b"BM\x36\0\0\0\0\0",
        b"RIFF\x24\0\0\0WEBPVP8 ",
    ];
    for (i, head) in heads.iter().enumerate() {
        // The name says text: only the content decides.
        let path = file(&dir, &format!("pic{i}.txt"), head);
        assert_eq!(reg.register(&path, OWNER), Err(AttachError::Image), "{i}");
    }
}

#[test]
fn attach_the_size_limit_is_128_mib_exactly() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let over = dir.path().join("over.log");
    std::fs::File::create(&over)
        .unwrap()
        .set_len(MAX_ATTACH_BYTES + 1)
        .unwrap();
    assert_eq!(reg.register(&over, OWNER), Err(AttachError::TooLarge));
    // Exactly at the limit the size passes; the zero bytes of a sparse file
    // are then refused as binary, which shows the size check let it by.
    let at = dir.path().join("at.log");
    std::fs::File::create(&at)
        .unwrap()
        .set_len(MAX_ATTACH_BYTES)
        .unwrap();
    assert_eq!(reg.register(&at, OWNER), Err(AttachError::Binary));
}

#[test]
fn attach_a_stray_invalid_byte_is_read_lossily_not_refused() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "s.log", b"ok line\nbad \xff byte\nlast\n");
    assert_eq!(info.lines, 3);
    let got = reg.read(&info.token, OWNER, 1, 10).unwrap();
    assert_eq!(got.lines[1], "bad \u{fffd} byte");
}

#[test]
fn attach_counts_the_lines_of_a_multi_mib_file_and_reads_any_part() {
    let dir = TempDir::new();
    let bytes = numbered(120_000);
    assert!(bytes.len() > 4 * 1024 * 1024);
    let (reg, info) = attach(&dir, "big.log", &bytes);
    assert_eq!(info.lines, 120_000);
    assert_eq!(info.head.len(), HEAD_LINES);
    assert!(info.head[0].starts_with("line 1 "));
    for from in [1_u64, 999, 1000, 1001, 2000, 77_777, 119_999] {
        let got = reg.read(&info.token, OWNER, from, 3).unwrap();
        assert_eq!(got.first, from);
        assert!(
            got.lines[0].starts_with(&format!("line {from} ")),
            "{from}: {:?}",
            got.lines[0]
        );
        assert_eq!(got.total, 120_000);
    }
}

#[test]
fn attach_a_read_stops_at_the_end_and_past_it_is_empty() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "a.log", b"1\n2\n3\n");
    let tail = reg.read(&info.token, OWNER, 2, 100).unwrap();
    assert_eq!(tail.lines, vec!["2", "3"]);
    let past = reg.read(&info.token, OWNER, 4, 5).unwrap();
    assert!(past.lines.is_empty());
}

#[test]
fn attach_a_long_line_is_cut_with_the_cut_said() {
    let dir = TempDir::new();
    let mut bytes = vec![b'x'; MAX_LINE_BYTES + 500];
    bytes.extend_from_slice(b"\nnext\n");
    let (reg, info) = attach(&dir, "long.log", &bytes);
    let got = reg.read(&info.token, OWNER, 1, 2).unwrap();
    assert!(got.lines[0].starts_with(&"x".repeat(MAX_LINE_BYTES)));
    assert!(got.lines[0].contains("500"), "{}", got.lines[0]);
    assert_eq!(got.lines[1], "next");
}

#[test]
fn attach_the_head_is_at_most_40_lines_and_8_kib() {
    let dir = TempDir::new();
    let (_, many) = attach(&dir, "m.log", &numbered(500));
    assert_eq!(many.head.len(), HEAD_LINES);
    let wide = format!("{}\n", "w".repeat(3000)).repeat(10);
    let (_, fat) = attach(&dir, "w.log", wide.as_bytes());
    let bytes: usize = fat.head.iter().map(String::len).sum();
    assert!(bytes <= HEAD_BYTES, "{bytes}");
    assert!(!fat.head.is_empty());
}

#[test]
fn attach_search_finds_literal_text_with_line_numbers() {
    let dir = TempDir::new();
    let mut text = numbered(5000);
    text.extend_from_slice(b"ERROR [boot] panic (a+b)\n");
    let (reg, info) = attach(&dir, "e.log", &text);
    let found = reg
        .search(&info.token, OWNER, "(a+b)", 20, &mut || false)
        .unwrap();
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.hits[0].line, 5001);
    assert!(found.hits[0].text.starts_with("ERROR"));
    assert!(!found.more);
}

#[test]
fn attach_search_stops_at_max_hits_and_says_there_are_more() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "a.log", &numbered(300));
    let found = reg
        .search(&info.token, OWNER, "payload", 5, &mut || false)
        .unwrap();
    assert_eq!(found.hits.len(), 5);
    assert_eq!(found.hits[4].line, 5);
    assert!(found.more);
}

#[test]
fn attach_search_ends_when_asked_to_stop() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "a.log", &numbered(20_000));
    let got = reg.search(&info.token, OWNER, "zzz", 5, &mut || true);
    assert_eq!(got, Err(ReadError::Cancelled));
}

#[test]
fn attach_an_unknown_token_and_another_owner_are_the_same_answer() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "a.log", b"x\n");
    assert_eq!(
        reg.read("0123456789abcdef0123456789abcdef", OWNER, 1, 1),
        Err(ReadError::Gone)
    );
    assert_eq!(reg.read(&info.token, "other", 1, 1), Err(ReadError::Gone));
    assert_eq!(reg.info(&info.token, "other"), Err(ReadError::Gone));
}

#[test]
fn attach_a_file_that_changed_or_is_gone_is_not_read() {
    let dir = TempDir::new();
    let path = file(&dir, "a.log", b"one\ntwo\n");
    let reg = AttachRegistry::new();
    let info = reg.register(&path, OWNER).unwrap();
    assert!(reg.read(&info.token, OWNER, 1, 1).is_ok());

    std::fs::write(&path, b"one\ntwo\nthree, appended\n").unwrap();
    assert_eq!(reg.read(&info.token, OWNER, 1, 1), Err(ReadError::Gone));
    assert_eq!(
        reg.search(&info.token, OWNER, "one", 3, &mut || false),
        Err(ReadError::Gone)
    );
    assert_eq!(reg.info(&info.token, OWNER), Err(ReadError::Gone));

    std::fs::remove_file(&path).unwrap();
    assert_eq!(reg.read(&info.token, OWNER, 1, 1), Err(ReadError::Gone));
}

#[test]
fn attach_a_path_with_dots_is_resolved_before_it_is_kept() {
    let dir = TempDir::new();
    file(&dir, "a.log", b"x\n");
    std::fs::create_dir_all(dir.path().join("sub")).unwrap();
    let roundabout = dir.path().join("sub").join("..").join("a.log");
    let reg = AttachRegistry::new();
    let info = reg.register(&roundabout, OWNER).unwrap();
    assert_eq!(info.name, "a.log");
}

#[test]
fn attach_a_file_is_noted_as_audited_once_per_conversation() {
    let dir = TempDir::new();
    let (reg, info) = attach(&dir, "a.log", b"x\n");
    assert!(reg.first_audit(&info.token, "conv-1"));
    assert!(!reg.first_audit(&info.token, "conv-1"));
    assert!(
        reg.first_audit(&info.token, "conv-2"),
        "another conversation audits it again"
    );
    reg.forget_audit(&info.token, "conv-1");
    assert!(
        reg.first_audit(&info.token, "conv-1"),
        "a failed write is tried again"
    );
    assert!(
        !reg.first_audit("unknown-token", "conv-1"),
        "an unknown token is never audited"
    );
}

#[test]
fn attach_a_serial_log_with_a_few_stray_nul_bytes_is_text_and_shows_them_as_a_mark() {
    // Terminal logs now and then carry a 0x00 (maintainer 2026-12-08, PuTTY logs).
    let dir = TempDir::new();
    let mut bytes = numbered(3000);
    bytes.extend_from_slice(b"before\0after\n");
    let at = bytes.len() / 2;
    bytes.insert(at, 0);
    bytes.push(b'\n');
    let (reg, info) = attach(&dir, "putty.txt", &bytes);
    let got = reg.read(&info.token, OWNER, info.lines - 1, 1).unwrap();
    assert!(
        got.lines[0].contains("before\u{2400}after"),
        "{:?}",
        got.lines
    );
    assert!(!got.lines.iter().any(|l| l.contains('\0')));
}

#[test]
fn attach_a_file_that_is_mostly_nul_bytes_is_still_binary() {
    let dir = TempDir::new();
    let mut bytes = b"MZ header".to_vec();
    bytes.extend(std::iter::repeat_n(0_u8, 4096));
    let reg = AttachRegistry::new();
    assert_eq!(
        reg.register(&file(&dir, "blob.dll", &bytes), OWNER),
        Err(AttachError::Binary)
    );
}
