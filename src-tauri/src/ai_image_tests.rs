//! Attached images against the real app pieces (DESIGN.md 4.17.5, ADR-0063,
//! AC-195 to AC-200). The pixels are made-up bytes with a PNG header.

use super::*;

/// A made-up image: the PNG signature, a header with a size, and filler.
fn png_bytes() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend_from_slice(&64_u32.to_be_bytes());
    b.extend_from_slice(&48_u32.to_be_bytes());
    b.extend_from_slice(b"SANITIZED-TEST-PIXELS-0123456789");
    b
}

/// Standard base64 with padding, written out so the test does not use the
/// encoder it checks.
fn pixels_b64() -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in png_bytes().chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The scripted model takes images from here on.
fn vision_endpoint(r: &Rig) {
    r.vision.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// An image attached to the general conversation, as a drop does.
fn attach_image(r: &Rig, name: &str) -> (serux_agent::Card, String) {
    let path = r.env.home().join(name);
    std::fs::write(&path, png_bytes()).unwrap();
    let owner = r.ai.attach_owner(&None).unwrap();
    let got = r.ai.attachments().register_attachment(&path, &owner);
    let Ok(serux_store::attach::Attached::Image(info)) = got else {
        panic!("not an image: {got:?}");
    };
    let card = serux_agent::Card::Image(serux_agent::file_ref::ImageRef::new(&info.token));
    (card, info.token)
}

fn send_image(r: &Rig, card: &serux_agent::Card, confirmed: &[String]) -> Result<(), OpError> {
    r.ai.send_tab_with_images(
        &None,
        "what is this".into(),
        vec![card.clone()],
        false,
        confirmed.to_vec(),
    )
}

#[test]
fn image_a_confirmed_image_reaches_the_request_and_the_record_has_no_pixels() {
    let r = rig(vec![answer()]);
    vision_endpoint(&r);
    let (card, token) = attach_image(&r, "shot.png");

    send_image(&r, &card, &[token]).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let req = &r.adapter.requests()[0];
    let image = req.history[0]
        .blocks
        .iter()
        .find_map(|b| match b {
            serux_llm::ContentBlock::Image(i) => Some(i.clone()),
            _ => None,
        })
        .expect("an image block");
    assert_eq!(&*image.data, pixels_b64());
    assert_eq!(image.media_type, "image/png");

    let dir = r.conversation_dir().expect("a conversation");
    for path in files_under(&dir) {
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(
            !text.contains(&pixels_b64()),
            "pixels in {}",
            path.display()
        );
        assert!(
            !text.contains("SANITIZED-TEST-PIXELS"),
            "{}",
            path.display()
        );
    }
    let chat = std::fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    assert!(chat.contains("\"kind\":\"image\""), "{chat}");
    assert!(chat.contains("\"media_type\":\"image/png\""), "{chat}");
}

#[test]
fn image_an_image_that_was_not_confirmed_is_not_sent() {
    let r = rig(vec![answer()]);
    vision_endpoint(&r);
    let (card, token) = attach_image(&r, "shot.png");

    assert_eq!(send_image(&r, &card, &[]), Err(OpError::ImageNotConfirmed));
    assert_eq!(
        send_image(&r, &card, &["another".to_owned()]),
        Err(OpError::ImageNotConfirmed)
    );
    assert!(r.adapter.requests().is_empty());

    // A confirmation counts for the message it came with, not the next one.
    send_image(&r, &card, &[token]).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    assert_eq!(send_image(&r, &card, &[]), Err(OpError::ImageNotConfirmed));
}

#[test]
fn image_a_model_without_vision_refuses_the_send() {
    let r = rig(vec![answer()]);
    let (card, token) = attach_image(&r, "shot.png");

    assert_eq!(
        send_image(&r, &card, &[token]),
        Err(OpError::ImageUnsupported)
    );
    assert!(r.adapter.requests().is_empty());
}

#[test]
fn image_audit_added_and_sent_are_on_record_before_the_request_with_no_path() {
    let r = rig(vec![answer()]);
    vision_endpoint(&r);
    let (card, token) = attach_image(&r, "shot.png");

    send_image(&r, &card, std::slice::from_ref(&token)).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let types = r.audit_types();
    let at = |name: &str| types.iter().position(|t| t == name).unwrap();
    assert!(at("attachment.added") < at("attachment.sent"), "{types:?}");
    assert!(at("attachment.sent") < at("llm.request"), "{types:?}");
    let events = r.lines("events.jsonl");
    let sent = events
        .iter()
        .find(|e| e["type"] == "attachment.sent")
        .expect("sent");
    let payload = &sent["payload"];
    assert_eq!(payload["attachment_id"], token);
    assert_eq!(payload["name"], "shot.png");
    assert_eq!(payload["kind"], "image");
    assert_eq!(payload["media_type"], "image/png");
    assert_eq!(payload["bytes"], png_bytes().len());
    assert_eq!(payload["endpoint_id"], "main");
    assert_eq!(payload["model"], "m1");
    let all = serde_json::to_string(&events).unwrap();
    assert!(!all.contains(&r.env.home().to_string_lossy().to_string()));
    assert!(!all.contains("SANITIZED-TEST-PIXELS"));
}

#[test]
fn image_audit_a_second_message_adds_one_more_sent_and_no_second_added() {
    let r = rig(vec![answer(), answer()]);
    vision_endpoint(&r);
    let (card, token) = attach_image(&r, "shot.png");
    send_image(&r, &card, std::slice::from_ref(&token)).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    r.send("and more").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    let types = r.audit_types();
    let count = |name: &str| types.iter().filter(|t| *t == name).count();
    assert_eq!(count("attachment.added"), 1, "{types:?}");
    // The image is in the history, so the second request carries it again.
    assert_eq!(count("attachment.sent"), 2, "{types:?}");
}

#[test]
fn image_another_tab_cannot_read_or_send_the_pixels() {
    let r = rig(vec![answer()]);
    vision_endpoint(&r);
    let (_, token) = attach_image(&r, "shot.png");

    let other = r.ai.attachments().image_data(&token, "ssh:other-tab");
    assert_eq!(other, Err(serux_store::attach::ReadError::Gone));
    let unknown = r.ai.attachments().image_data("0".repeat(32).as_str(), "x");
    assert_eq!(unknown, other);
    let ours = crate::attach_commands::image_bytes(&r.ai, &None, &token).unwrap();
    assert_eq!(ours, png_bytes());
    let closed = crate::attach_commands::image_bytes(&r.ai, &Some("ssh:not-open".into()), &token);
    assert_eq!(closed, Err("gone".to_owned()));
}

#[test]
fn image_the_model_check_at_add_time_names_the_model() {
    let r = rig(vec![answer()]);
    assert_eq!(r.ai.vision_of(&None), Some(("m1".to_owned(), false)));
    vision_endpoint(&r);
    assert_eq!(r.ai.vision_of(&None), Some(("m1".to_owned(), true)));
}
