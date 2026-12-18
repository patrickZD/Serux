//! `read_pdf` with `render` in the tool loop (DESIGN.md 4.17.6, ADR-0070 G3).
//! The text comes back as for any read. The pages are drawn only for a model
//! that takes images, and they go out only after the person confirms them on a
//! card that waits mid-turn (RL-08). A refusal, a failed draw or a stop leaves
//! the text result as it is.

use serux_llm::ImageBlock;

use super::{sealed, Ctx, Outcome};
use crate::ports::Refusal;
use crate::state::TurnStep;
use crate::tools::{PdfPageImage, ReadPdf, ReadTool, ToolEnv};
use crate::web::ask::{PageThumb, PdfPassword, WebAnswer, WebAsk, WebAskKind};

pub(super) async fn read_with_images(
    ctx: &Ctx<'_>,
    env: &Result<ToolEnv, Refusal>,
    call_id: &str,
    call: ReadPdf,
    max_bytes: u64,
) -> Outcome {
    let Ok(env) = env else {
        return super::failed();
    };
    unlock(ctx, env, call_id, &call.token).await;
    let output = ReadTool::ReadPdf(call.clone()).run(env, max_bytes).await;
    let failed_read = output.is_error;
    let text = sealed(&*env.redactor, output);
    if failed_read || !call.render || !ctx.port.vision() {
        return text;
    }
    let Some(images) = draw(env, &call).await else {
        return text;
    };
    let answer = ask(ctx, call_id, &images).await;
    if let Some(reader) = env.pdf_reader.clone() {
        let token = call.token.clone();
        let _ = tokio::task::spawn_blocking(move || reader.release_pages(&token)).await;
    }
    if answer == WebAnswer::Allow {
        let blocks: Vec<ImageBlock> = images.into_iter().map(|p| p.image).collect();
        // Name and hash only: a resumed conversation can say the pages were there.
        ctx.port.record_pdf_images(call_id, &blocks);
        ctx.shared.turn_step(
            ctx.gen,
            TurnStep::ToolImages {
                call_id: call_id.to_owned(),
                images: blocks,
            },
        );
    }
    text
}

/// The most passwords one call may try.
const MAX_PASSWORD_TRIES: usize = 3;

/// An encrypted file stops the turn at a password card. A wrong password asks
/// again, up to three times; cancel, a stop or the third miss leaves the file
/// locked, and the read then fails as "encrypted".
async fn unlock(ctx: &Ctx<'_>, env: &ToolEnv, call_id: &str, token: &str) {
    let Some(reader) = env.pdf_reader.clone() else {
        return;
    };
    let (r, t) = (reader.clone(), token.to_owned());
    let locked = tokio::task::spawn_blocking(move || r.needs_password(&t))
        .await
        .unwrap_or(false);
    if !locked {
        return;
    }
    for attempt in 0..MAX_PASSWORD_TRIES {
        let Some(password) = ask_password(ctx, call_id, attempt > 0).await else {
            return;
        };
        let (r, t) = (reader.clone(), token.to_owned());
        let opened = tokio::task::spawn_blocking(move || r.unlock(&t, &password))
            .await
            .unwrap_or(false);
        if opened {
            return;
        }
    }
}

/// Put the password card on the call and wait. `None` is cancel, or a card that
/// was dropped (a stop). `retry` marks the card after a wrong password; the
/// card never carries a password (RL-03).
async fn ask_password(ctx: &Ctx<'_>, call_id: &str, retry: bool) -> Option<PdfPassword> {
    let waiting = ctx.shared.open_password_ask(call_id);
    let card = WebAsk {
        kind: WebAskKind::PdfPassword,
        subject: String::new(),
        detail: retry.then(|| "wrong".to_owned()),
        questions: Vec::new(),
        images: Vec::new(),
    };
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAsking {
            call_id: call_id.to_owned(),
            ask: card,
        },
    );
    let answer = waiting.await.ok().flatten();
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAnswered {
            call_id: call_id.to_owned(),
        },
    );
    answer
}

/// Draw the pages off the async threads. Any failure means no images.
async fn draw(env: &ToolEnv, call: &ReadPdf) -> Option<Vec<PdfPageImage>> {
    let reader = env.pdf_reader.clone()?;
    let (token, pages) = (call.token.clone(), call.pages.clone());
    let drawn = tokio::task::spawn_blocking(move || reader.render_pages(&token, pages.as_deref()))
        .await
        .ok()?
        .ok()?;
    (!drawn.is_empty()).then_some(drawn)
}

/// The pages as the card says them: "3" or "1-2".
fn subject_of(images: &[PdfPageImage]) -> String {
    let first = images.first().map_or(0, |p| p.page);
    let last = images.last().map_or(0, |p| p.page);
    if first == last {
        first.to_string()
    } else {
        format!("{first}-{last}")
    }
}

/// Put the card on the call and wait. A dropped card (the window went away, a
/// stop) is a refusal, so nothing is sent.
async fn ask(ctx: &Ctx<'_>, call_id: &str, images: &[PdfPageImage]) -> WebAnswer {
    let waiting = ctx.shared.open_ask(call_id, WebAskKind::PdfImages);
    let card = WebAsk {
        kind: WebAskKind::PdfImages,
        subject: subject_of(images),
        detail: None,
        questions: Vec::new(),
        images: images
            .iter()
            .map(|p| PageThumb {
                page: p.page,
                id: p.image.id.clone(),
            })
            .collect(),
    };
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAsking {
            call_id: call_id.to_owned(),
            ask: card,
        },
    );
    let answer = waiting.await.unwrap_or(WebAnswer::Deny);
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAnswered {
            call_id: call_id.to_owned(),
        },
    );
    answer
}
