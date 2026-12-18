//! `read_pdf` with `render` in the tool loop (DESIGN.md 4.17.6, ADR-0070 G3,
//! AC-230): the page images go to the model only after the person confirms them
//! on a card that waits mid-turn, and only to a model that takes images.

use super::*;
use crate::tools::{PdfAuditFacts, PdfFail, PdfPageImage, PdfPageResult, PdfReadResult, PdfReader};

const CALL: &str = r#"{"token":"pdf-a1","pages":"1-2","render":true}"#;

/// One PDF of two pages. Counts what it was asked to draw.
#[derive(Default)]
struct Pdf {
    drawn: AtomicUsize,
    /// The tokens whose drawn pages were let go.
    released: Mutex<Vec<String>>,
    /// The password the file needs, when it is encrypted.
    lock: Mutex<Option<String>>,
    unlocked: std::sync::atomic::AtomicBool,
    /// Every password tried, in order.
    tries: Mutex<Vec<String>>,
}

fn image(page: u32) -> PdfPageImage {
    PdfPageImage {
        page,
        image: serux_llm::ImageBlock {
            id: format!("pdf-a1-p{page}"),
            name: format!("page-{page}.png"),
            media_type: "image/png".into(),
            bytes: 4,
            sha256: "00".repeat(32),
            tokens: 100,
            data: "AAAA".into(),
        },
    }
}

impl PdfReader for Pdf {
    fn read_pdf(&self, _token: &str, _pages: Option<&str>) -> Result<PdfReadResult, PdfFail> {
        if self.needs_password("") {
            return Err(PdfFail::Encrypted);
        }
        let page = |n| PdfPageResult {
            page: n,
            text: format!("text of page {n}"),
            has_figure: true,
            no_text_layer: false,
            status: "ok",
        };
        Ok(PdfReadResult {
            pages: vec![page(1), page(2)],
            next: None,
            text_bytes: 30,
        })
    }
    fn file_hash(&self, _token: &str) -> Option<String> {
        Some("00".repeat(32))
    }
    fn needs_password(&self, _token: &str) -> bool {
        self.lock.lock().unwrap().is_some() && !self.unlocked.load(Ordering::SeqCst)
    }
    fn unlock(&self, _token: &str, password: &crate::web::ask::PdfPassword) -> bool {
        self.tries
            .lock()
            .unwrap()
            .push(password.expose().to_owned());
        let ok = self.lock.lock().unwrap().as_deref() == Some(password.expose());
        if ok {
            self.unlocked.store(true, Ordering::SeqCst);
        }
        ok
    }
    fn audit(&self, _facts: &PdfAuditFacts) -> bool {
        true
    }
    fn render_pages(
        &self,
        _token: &str,
        _pages: Option<&str>,
    ) -> Result<Vec<PdfPageImage>, PdfFail> {
        self.drawn.fetch_add(1, Ordering::SeqCst);
        Ok(vec![image(1), image(2)])
    }
    fn release_pages(&self, token: &str) {
        self.released.lock().unwrap().push(token.to_owned());
    }
}

fn started(vision: bool) -> (Env, Arc<Pdf>) {
    let e = env(vec![calls(&[("a", "read_pdf", CALL)]), answer("done")]);
    let pdf = Arc::new(Pdf::default());
    *e.rig.pdf.lock().unwrap() = Some(pdf.clone());
    e.rig.vision.store(vision, Ordering::SeqCst);
    e.send("what does the table on page 2 say?");
    (e, pdf)
}

/// The images the request at `index` carries, in order.
fn images_of(e: &Env, index: usize) -> usize {
    let req = &e.requests()[index];
    let blocks = req.history.iter().flat_map(|m| m.blocks.iter());
    blocks
        .filter(|b| matches!(b, ContentBlock::Image(_)))
        .count()
}

#[test]
fn pdf_render_a_model_without_vision_gets_the_text_and_nothing_is_drawn_or_asked() {
    let (e, pdf) = started(false);
    assert!(e.until_event(completed));

    assert_eq!(pdf.drawn.load(Ordering::SeqCst), 0);
    assert_eq!(images_of(&e, 1), 0);
    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2, "{result:?}");
    assert!(result.1.contains("text of page 2"), "{}", result.1);
}

#[test]
fn pdf_render_the_card_names_the_pages_and_the_turn_waits() {
    let (e, pdf) = started(true);

    let (call_id, ask) = wait_asking(&e);

    assert_eq!(call_id, "a");
    assert_eq!(ask.kind, WebAskKind::PdfImages);
    assert_eq!(ask.subject, "1-2");
    // Drawn, but nothing has been sent: the request is not made.
    assert_eq!(pdf.drawn.load(Ordering::SeqCst), 1);
    assert_eq!(e.requests().len(), 1);
}

#[test]
fn pdf_render_the_card_lists_each_page_with_its_token_and_no_pixels() {
    let (e, _pdf) = started(true);

    let (_, ask) = wait_asking(&e);

    let pages: Vec<(u32, &str)> = ask.images.iter().map(|i| (i.page, i.id.as_str())).collect();
    assert_eq!(pages, [(1, "pdf-a1-p1"), (2, "pdf-a1-p2")]);
    // The card is a record of tokens: the window asks for the pixels by token.
    assert!(!serde_json::to_string(&ask).unwrap().contains("AAAA"));
}

#[test]
fn pdf_render_declining_sends_the_text_and_no_image() {
    let (e, _pdf) = started(true);
    wait_asking(&e);

    e.conv.answer_web("a", WebAnswer::Deny).unwrap();
    assert!(e.until_event(completed));

    assert_eq!(images_of(&e, 1), 0);
    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2);
    assert!(result.1.contains("text of page 2"), "{}", result.1);
}

#[test]
fn pdf_render_confirming_puts_the_images_in_the_message_of_the_results() {
    let (e, _pdf) = started(true);
    wait_asking(&e);

    e.conv.answer_web("a", WebAnswer::Allow).unwrap();
    assert!(e.until_event(completed));

    assert_eq!(images_of(&e, 1), 2);
    // The images follow the results in the same user message.
    let last = e.requests()[1].history.last().unwrap().clone();
    assert!(matches!(last.blocks[0], ContentBlock::ToolResult { .. }));
    assert!(matches!(last.blocks[1], ContentBlock::Image(_)));
    // Audited before the request goes (RL-10).
    assert_eq!(e.rig.image_audits.lock().unwrap().last(), Some(&2));
}

#[test]
fn pdf_render_an_audit_that_cannot_be_written_sends_no_image() {
    let (e, _pdf) = started(true);
    wait_asking(&e);
    e.rig.image_audit_ok.store(false, Ordering::SeqCst);

    e.conv.answer_web("a", WebAnswer::Allow).unwrap();
    std::thread::sleep(Duration::from_millis(300));

    assert_eq!(e.requests().len(), 1, "the second request was not made");
    // The first request audits with no image; no audit ever carried one.
    assert!(e.rig.image_audits.lock().unwrap().iter().all(|n| *n == 0));
}

#[test]
fn pdf_render_the_images_never_reach_the_record() {
    let (e, _pdf) = started(true);
    wait_asking(&e);

    e.conv.answer_web("a", WebAnswer::Allow).unwrap();
    assert!(e.until_event(completed));

    let chat = e.rig.chat.lock().unwrap();
    let tool_lines: Vec<String> = chat
        .iter()
        .filter(|(kind, _)| kind == "tool")
        .map(|(_, body)| body.to_string())
        .collect();
    assert!(
        tool_lines.iter().all(|l| !l.contains("AAAA")),
        "{tool_lines:?}"
    );
}

#[test]
fn pdf_render_the_record_keeps_each_page_by_name_and_hash_and_no_pixels() {
    let (e, _pdf) = started(true);
    wait_asking(&e);

    e.conv.answer_web("a", WebAnswer::Allow).unwrap();
    assert!(e.until_event(completed));

    let kept = e.rig.pdf_images.lock().unwrap().clone();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].0, "a");
    let names: Vec<&str> = kept[0].1.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["page-1.png", "page-2.png"]);
    assert!(kept[0].1.iter().all(|(_, h)| h.len() == 64));
}

#[test]
fn pdf_render_a_declined_card_records_no_image() {
    let (e, _pdf) = started(true);
    wait_asking(&e);

    e.conv.answer_web("a", WebAnswer::Deny).unwrap();
    assert!(e.until_event(completed));

    assert!(e.rig.pdf_images.lock().unwrap().is_empty());
}

#[test]
fn pdf_render_the_drawn_pages_are_let_go_when_the_card_is_answered() {
    for answer in [WebAnswer::Allow, WebAnswer::Deny] {
        let (e, pdf) = started(true);
        wait_asking(&e);
        // Held while the card waits: the window is looking at them.
        assert!(pdf.released.lock().unwrap().is_empty());

        e.conv.answer_web("a", answer).unwrap();
        assert!(e.until_event(completed));

        assert_eq!(*pdf.released.lock().unwrap(), ["pdf-a1"], "{answer:?}");
    }
}

// Encrypted PDF (DESIGN.md 4.17.6, AC-231).

const PLAIN: &str = r#"{"token":"pdf-a1","pages":"1-2"}"#;

fn locked(password: &str) -> (Env, Arc<Pdf>) {
    let e = env(vec![calls(&[("a", "read_pdf", PLAIN)]), answer("done")]);
    let pdf = Arc::new(Pdf::default());
    *pdf.lock.lock().unwrap() = Some(password.to_owned());
    *e.rig.pdf.lock().unwrap() = Some(pdf.clone());
    e.send("read it");
    (e, pdf)
}

fn pw(text: &str) -> Option<crate::web::ask::PdfPassword> {
    Some(crate::web::ask::PdfPassword::new(text.to_owned()))
}

#[test]
fn pdf_password_an_encrypted_file_stops_the_turn_at_a_card_with_no_text() {
    let (e, pdf) = locked("s3cret");

    let (call_id, ask) = wait_asking(&e);

    assert_eq!(call_id, "a");
    assert_eq!(ask.kind, WebAskKind::PdfPassword);
    assert!(ask.subject.is_empty() && ask.images.is_empty());
    assert!(pdf.tries.lock().unwrap().is_empty());
    assert_eq!(e.requests().len(), 1, "the turn waits");
}

#[test]
fn pdf_password_the_right_one_returns_the_text() {
    let (e, _pdf) = locked("s3cret");
    wait_asking(&e);

    e.conv.answer_pdf_password("a", pw("s3cret")).unwrap();
    assert!(e.until_event(completed));

    let result = &last_results(&e.requests()[1])[0];
    assert!(!result.2);
    assert!(result.1.contains("text of page 2"), "{}", result.1);
}

#[test]
fn pdf_password_a_wrong_one_asks_again_and_then_accepts_the_right_one() {
    let (e, pdf) = locked("s3cret");
    wait_asking(&e);
    e.conv.answer_pdf_password("a", pw("nope")).unwrap();
    // The card comes back, marked as a retry.
    assert!(e.until(|| {
        asking(&e).is_some_and(|(_, a)| a.kind == WebAskKind::PdfPassword && a.detail.is_some())
    }));

    e.conv.answer_pdf_password("a", pw("s3cret")).unwrap();
    assert!(e.until_event(completed));

    assert_eq!(*pdf.tries.lock().unwrap(), ["nope", "s3cret"]);
}

#[test]
fn pdf_password_three_wrong_ones_give_the_encrypted_result() {
    let (e, pdf) = locked("s3cret");
    wait_asking(&e);
    for tried in 0..3 {
        // Each answer is accepted once its card is open; the card of the next
        // try opens a moment after the earlier answer is counted.
        assert!(e.until(|| e.conv.answer_pdf_password("a", pw("nope")).is_ok()));
        assert!(e.until(|| pdf.tries.lock().unwrap().len() == tried + 1));
    }
    assert!(e.until_event(completed));

    assert_eq!(pdf.tries.lock().unwrap().len(), 3);
    let result = &last_results(&e.requests()[1])[0];
    assert!(result.2);
    assert!(result.1.contains("已加密"), "{}", result.1);
    assert!(!result.1.contains("nope"));
}

#[test]
fn pdf_password_cancelling_tries_nothing_and_gives_the_encrypted_result() {
    let (e, pdf) = locked("s3cret");
    wait_asking(&e);

    e.conv.answer_pdf_password("a", None).unwrap();
    assert!(e.until_event(completed));

    assert!(pdf.tries.lock().unwrap().is_empty());
    assert!(last_results(&e.requests()[1])[0].2);
}

#[test]
fn pdf_password_never_reaches_a_request_the_record_or_debug_output() {
    let (e, _pdf) = locked("s3cret-xyz");
    wait_asking(&e);
    e.conv.answer_pdf_password("a", pw("s3cret-xyz")).unwrap();
    assert!(e.until_event(completed));

    let requests = format!("{:?}", e.requests());
    let chat = format!("{:?}", e.rig.chat.lock().unwrap());
    assert!(!requests.contains("s3cret-xyz") && !chat.contains("s3cret-xyz"));
    assert!(!format!("{:?}", pw("s3cret-xyz")).contains("s3cret-xyz"));
}

#[test]
fn pdf_password_a_stop_while_the_card_waits_ends_the_wait() {
    let (e, _pdf) = locked("s3cret");
    wait_asking(&e);

    e.conv.stop();

    assert!(e.until_event(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(e.conv.answer_pdf_password("a", pw("s3cret")).is_err());
}
