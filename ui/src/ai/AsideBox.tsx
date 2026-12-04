import { useTranslation } from "react-i18next";

import type { Item, WebAnswer } from "./api";
import { ExternalLinksProvider } from "./ExternalLinks";
import { MessageList } from "./MessageList";
import type { AsideView } from "./useAside";

/** The part of the chat that is the side question: the last message of the person and what followed. */
function ownItems(items: readonly Item[]): readonly Item[] {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (items[i]?.kind === "user") {
      return items.slice(i);
    }
  }
  return items;
}

/** The text of the answer, for Copy: the assistant texts after the question, in order. */
function answerText(items: readonly Item[]): string {
  return items
    .flatMap((x) => (x.kind === "assistant" ? [x.text] : []))
    .join("\n\n");
}

/**
 * The temporary area of `/aside` above the box (DESIGN.md 4.9.17 (f), AC-224). It shows the
 * question and the answer as text and has Copy, Stop (while it runs) and Close. Nothing here
 * sends the answer to the conversation or a device. The answer is not kept: closing it, a
 * change of conversation or the end of the window drops it.
 */
export function AsideBox({
  view,
  onClose,
  onStop,
  onAnswerWeb,
  onCopy,
}: {
  view: AsideView;
  onClose: () => void;
  onStop: () => void;
  onAnswerWeb: (callId: string, answer: WebAnswer) => void;
  onCopy: (text: string) => void;
}) {
  const { t } = useTranslation();
  const chat = view.chat;
  const own = chat === null ? [] : ownItems(chat.items);
  const running = chat !== null && chat.phase !== "idle";
  const text = answerText(own);
  return (
    <section className="srx-ai__aside" role="region" aria-label={t("ai.aside.title")}>
      <header className="srx-ai__aside-head">
        <span className="srx-ai__aside-title">{t("ai.aside.title")}</span>
        <span className="srx-ai__aside-actions">
          {running && (
            <button type="button" onClick={onStop}>
              {t("ai.stop")}
            </button>
          )}
          {!running && text !== "" && (
            <button type="button" onClick={() => onCopy(text)}>
              {t("ai.aside.copy")}
            </button>
          )}
          <button type="button" onClick={onClose}>
            {t("ai.aside.close")}
          </button>
        </span>
      </header>
      {view.failure !== null && <p className="srx-ai__aside-error">{t(`ai.aside.failure.${view.failure}`)}</p>}
      {chat !== null && (
        <ExternalLinksProvider>
          <MessageList chat={{ ...chat, items: own }} onRetry={() => undefined} onAnswerWeb={onAnswerWeb} />
        </ExternalLinksProvider>
      )}
    </section>
  );
}
