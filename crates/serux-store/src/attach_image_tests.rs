use super::*;
use crate::attach::Attached;
use crate::testutil::TempDir;

const OWNER: &str = "ssh:10-0-0-1";

/// Header-only stand-ins: the type and size fields are real, the rest is zeros.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

fn gif(w: u16, h: u16) -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b.extend_from_slice(&[0; 8]);
    b
}

fn jpeg(w: u16, h: u16) -> Vec<u8> {
    // SOI, an APP0 segment of 16 bytes, then SOF0.
    let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0, 16];
    b.extend_from_slice(&[0; 14]);
    b.extend_from_slice(&[0xff, 0xc0, 0, 17, 8]);
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&[0; 10]);
    b
}

fn webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"RIFF\x1a\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&(w - 1).to_le_bytes()[..3]);
    b.extend_from_slice(&(h - 1).to_le_bytes()[..3]);
    b
}

fn webp_vp8l(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"RIFF\x1a\0\0\0WEBPVP8L\x0a\0\0\0\x2f".to_vec();
    b.extend_from_slice(&((w - 1) | ((h - 1) << 14)).to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b
}

fn webp_vp8(w: u16, h: u16) -> Vec<u8> {
    let mut b = b"RIFF\x1a\0\0\0WEBPVP8 \x0a\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&h.to_le_bytes());
    b
}

fn write(dir: &TempDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, bytes).expect("write");
    path
}

#[test]
fn image_the_four_formats_are_detected_by_their_first_bytes() {
    assert_eq!(detect(&png(1, 1)), Some(ImageKind::Png));
    assert_eq!(detect(&jpeg(1, 1)), Some(ImageKind::Jpeg));
    assert_eq!(detect(&gif(1, 1)), Some(ImageKind::Gif));
    assert_eq!(detect(&webp_vp8x(1, 1)), Some(ImageKind::Webp));
    assert_eq!(detect(b"BM\0\0\0\0"), None, "bmp is not one of the four");
    assert_eq!(detect(b"plain text"), None);
    assert_eq!(detect(b"RIFF\0\0\0\0WAVE"), None);
}

#[test]
fn image_sizes_come_from_each_header() {
    assert_eq!(dimensions(ImageKind::Png, &png(640, 480)), Some((640, 480)));
    assert_eq!(dimensions(ImageKind::Gif, &gif(30, 20)), Some((30, 20)));
    assert_eq!(
        dimensions(ImageKind::Jpeg, &jpeg(800, 600)),
        Some((800, 600))
    );
    let kinds = [
        webp_vp8x(1024, 768),
        webp_vp8l(1024, 768),
        webp_vp8(1024, 768),
    ];
    for bytes in kinds {
        assert_eq!(dimensions(ImageKind::Webp, &bytes), Some((1024, 768)));
    }
    assert_eq!(dimensions(ImageKind::Png, &png(0, 5)), None);
    assert_eq!(dimensions(ImageKind::Png, b"\x89PNG\r\n\x1a\n"), None);
}

#[test]
fn image_token_estimate_is_area_over_750_capped_and_flat_when_unknown() {
    assert_eq!(token_estimate(Some((750, 2))), 2);
    assert_eq!(token_estimate(Some((751, 2))), 3);
    assert_eq!(token_estimate(Some((1, 1))), 1);
    assert_eq!(token_estimate(Some((4000, 3000))), IMAGE_TOKENS_MAX);
    assert_eq!(token_estimate(None), IMAGE_TOKENS_MAX);
}

#[test]
fn image_the_hash_is_sha256_of_the_bytes() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn image_a_png_registers_with_facts_and_no_path() {
    let dir = TempDir::new();
    let path = write(&dir, "shot.png", &png(640, 480));
    let reg = AttachRegistry::new();
    let Ok(Attached::Image(info)) = reg.register_attachment(&path, OWNER) else {
        panic!("not an image");
    };
    assert_eq!(info.name, "shot.png");
    assert_eq!(info.media_type, "image/png");
    assert_eq!(info.bytes, png(640, 480).len() as u64);
    assert_eq!((info.width, info.height), (Some(640), Some(480)));
    assert_eq!(info.sha256, sha256_hex(&png(640, 480)));
    assert!(!format!("{info:?}").contains(dir.path().to_string_lossy().as_ref()));
}

#[test]
fn image_the_name_does_not_decide_the_type() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let text = write(&dir, "notes.png", b"just some text\nline two\n");
    assert!(matches!(
        reg.register_attachment(&text, OWNER),
        Ok(Attached::File(_))
    ));
    let pixels = write(&dir, "notes.txt", &png(2, 2));
    assert!(matches!(
        reg.register_attachment(&pixels, OWNER),
        Ok(Attached::Image(_))
    ));
    let binary = write(&dir, "blob.png", b"\0\x01\x02 not an image");
    assert_eq!(
        reg.register_attachment(&binary, OWNER),
        Err(AttachError::Binary)
    );
}

#[test]
fn image_over_five_mib_is_refused_before_it_is_read() {
    let dir = TempDir::new();
    let mut bytes = png(2, 2);
    bytes.resize(MAX_IMAGE_BYTES as usize + 1, 0);
    let big = write(&dir, "big.png", &bytes);
    let reg = AttachRegistry::new();
    assert_eq!(
        reg.register_attachment(&big, OWNER),
        Err(AttachError::ImageTooLarge)
    );
    bytes.truncate(MAX_IMAGE_BYTES as usize);
    let exact = write(&dir, "exact.png", &bytes);
    assert!(reg.register_attachment(&exact, OWNER).is_ok());
}

#[test]
fn image_a_folder_is_refused() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    assert_eq!(
        reg.register_attachment(dir.path(), OWNER),
        Err(AttachError::Directory)
    );
}

#[test]
fn image_pixels_are_read_only_by_the_owner_tab() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let path = write(&dir, "a.png", &png(3, 3));
    let Ok(Attached::Image(info)) = reg.register_attachment(&path, OWNER) else {
        panic!("not an image");
    };
    let got = reg.image_data(&info.token, OWNER).expect("own pixels");
    assert_eq!(got.media_type, "image/png");
    assert_eq!(*got.bytes, png(3, 3));
    assert_eq!(
        reg.image_data(&info.token, "ssh:other"),
        Err(ReadError::Gone)
    );
    assert_eq!(
        reg.image_info(&info.token, "ssh:other"),
        Err(ReadError::Gone)
    );
    assert_eq!(reg.image_data("nope", OWNER), Err(ReadError::Gone));
    // The same answer as for an unknown token: nothing says the token exists.
    assert_eq!(reg.image_data(&info.token, ""), reg.image_data("nope", ""));
}

#[test]
fn image_audit_note_is_once_per_conversation_and_can_be_taken_back() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let path = write(&dir, "a.png", &png(3, 3));
    let Ok(Attached::Image(info)) = reg.register_attachment(&path, OWNER) else {
        panic!("not an image");
    };
    assert!(reg.first_audit(&info.token, "c1"));
    assert!(!reg.first_audit(&info.token, "c1"));
    reg.forget_audit(&info.token, "c1");
    assert!(reg.first_audit(&info.token, "c1"));
    assert!(reg.first_audit(&info.token, "c2"));
}

#[test]
fn image_a_removed_image_is_gone() {
    let dir = TempDir::new();
    let reg = AttachRegistry::new();
    let path = write(&dir, "a.png", &png(3, 3));
    let Ok(Attached::Image(info)) = reg.register_attachment(&path, OWNER) else {
        panic!("not an image");
    };
    reg.forget_image(&info.token, "ssh:other");
    assert!(reg.image_data(&info.token, OWNER).is_ok());
    reg.forget_image(&info.token, OWNER);
    assert_eq!(reg.image_data(&info.token, OWNER), Err(ReadError::Gone));
}

#[test]
fn page_image_names_the_page_and_counts_what_the_bytes_say() {
    let bytes = png(1275, 1650);

    let (info, data) = page_image("pdf-a1", 3, &bytes).expect("a PNG");

    assert_eq!(info.token, "pdf-a1-p3");
    assert_eq!(info.name, "page-3.png");
    assert_eq!(info.media_type, "image/png");
    assert_eq!(info.bytes, bytes.len() as u64);
    assert_eq!(info.sha256, sha256_hex(&bytes));
    assert_eq!((info.width, info.height), (Some(1275), Some(1650)));
    // The size sets the tokens, capped like any image.
    assert_eq!(info.tokens(), IMAGE_TOKENS_MAX);
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;
    assert_eq!(STANDARD.decode(data).expect("base64"), bytes);
}

#[test]
fn page_image_refuses_bytes_that_are_not_a_png() {
    assert!(page_image("pdf-a1", 1, b"%PDF-1.7").is_none());
    assert!(page_image("pdf-a1", 1, &[]).is_none());
}

#[test]
fn held_page_image_is_readable_by_its_own_tab_only_and_forgotten_on_release() {
    let reg = AttachRegistry::default();
    let bytes = png(1275, 1650);
    let (info, _) = page_image("pdf-a1", 2, &bytes).expect("a PNG");

    reg.hold_page_image(&info, bytes.clone(), OWNER);

    assert_eq!(
        reg.image_data(&info.token, OWNER)
            .expect("held")
            .bytes
            .as_ref(),
        &bytes
    );
    // Another tab gets the same answer as for a token that does not exist.
    assert!(reg.image_data(&info.token, "ssh:other").is_err());
    reg.forget_image(&info.token, OWNER);
    assert!(reg.image_data(&info.token, OWNER).is_err());
}

#[test]
fn held_page_image_is_not_counted_as_a_file_the_person_attached() {
    // It is memory only: no path, and nothing the attach limits count.
    let reg = AttachRegistry::default();
    let bytes = png(10, 10);
    let (info, _) = page_image("pdf-a1", 1, &bytes).expect("a PNG");

    reg.hold_page_image(&info, bytes, OWNER);

    assert!(reg.info(&info.token, OWNER).is_err());
}

#[test]
fn forgetting_the_pages_of_a_pdf_leaves_its_other_pages_and_other_images_alone() {
    let reg = AttachRegistry::default();
    let bytes = png(10, 10);
    let hold = |pdf: &str, page: u32| {
        let (info, _) = page_image(pdf, page, &bytes).expect("a PNG");
        reg.hold_page_image(&info, bytes.clone(), OWNER);
        info.token
    };
    let (a1, a2, b1) = (hold("pdf-a", 1), hold("pdf-a", 2), hold("pdf-b", 1));

    reg.forget_page_images("pdf-a", OWNER);

    assert!(reg.image_data(&a1, OWNER).is_err());
    assert!(reg.image_data(&a2, OWNER).is_err());
    assert!(reg.image_data(&b1, OWNER).is_ok());
}

#[test]
fn forgetting_the_pages_of_a_pdf_of_another_tab_does_nothing() {
    let reg = AttachRegistry::default();
    let bytes = png(10, 10);
    let (info, _) = page_image("pdf-a", 1, &bytes).expect("a PNG");
    reg.hold_page_image(&info, bytes, OWNER);

    reg.forget_page_images("pdf-a", "ssh:other");

    assert!(reg.image_data(&info.token, OWNER).is_ok());
}
