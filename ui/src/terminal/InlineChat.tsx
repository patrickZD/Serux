import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import type { ReferenceCard as Card } from "../ai/references";
import { Icon } from "../theme/Icon";

/** The tab or device the selection came from. */
function sourceOf(card: Card): string {
  return card.quote?.label ?? card.deviceName;
}

/** The selected lines as one text, as the card holds them. Shown as text only (RL-15). */
function textOf(card: Card): string {
  return card.quote?.text ?? card.lines.join("\n");
}

/**
 * The selection as figure 5 draws it: one chip with where it came from, how many
 * lines, and the first row. Hovering or focusing it shows the lines. It is small
 * on purpose: the box covers the rows under it, so every row it takes is one the
 * person cannot see.
 */
function Chip({ card }: { card: Card }) {
  const { t } = useTranslation();
  return (
    <div className="srx-inline__chip" tabIndex={0}>
      <b>{sourceOf(card)}</b>
      <span className="srx-inline__meta">{t("ref.quoteLines", { count: card.quote === undefined ? card.count : textOf(card).split("\n").length })}</span>
      <span className="srx-inline__preview">{card.firstRow}</span>
      <pre className="srx-inline__pop" aria-label={t("ref.previewOf")}>
        {textOf(card)}
      </pre>
    </div>
  );
}

/**
 * The inline chat box under a selected terminal row (AC-177, DESIGN.md 4.14.7,
 * figure 5). This is the shell: the selection as a chip, a text input
 * and a way to close. The turn, the reply and "move to the sidebar" are T149 and
 * come in through `onSubmit`; while it is not given, Enter does nothing.
 *
 * Every key typed here stops at this box: it must reach neither the terminal nor
 * the window's key handlers, or a letter typed into the box could be sent to the
 * device. The card text is shown as text only (RL-15).
 */
export function InlineChat({
  card,
  reply,
  onClose,
  onSubmit,
}: {
  card: Card;
  /** The model's reply so far. The box keeps its size; a longer text scrolls inside it. Shown as text only (RL-15). */
  reply?: string;
  onClose: () => void;
  /** T149 seam: the person's question. Not given until a turn can be made. */
  onSubmit?: (text: string, card: Card) => void;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState("");

  const replyRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // Follow the end of a growing reply.
  useEffect(() => {
    const el = replyRef.current;
    if (el !== null) {
      el.scrollTop = el.scrollHeight;
    }
  }, [reply]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
      return;
    }
    const composing = event.nativeEvent.isComposing || event.key === "Process";
    if (event.key === "Enter" && !event.shiftKey && !composing && event.target === inputRef.current) {
      event.preventDefault();
      const question = text.trim();
      if (onSubmit !== undefined && question !== "") {
        onSubmit(question, card);
        setText("");
      }
    }
  };

  const stop = (event: KeyboardEvent<HTMLElement>) => event.stopPropagation();

  return (
    <div
      className="srx-inline"
      role="dialog"
      aria-label={t("inline.title")}
      data-focus-scope="inline-chat"
      onKeyDown={onKeyDown}
      onKeyUp={stop}
      onKeyPress={stop}
    >
      <div className="srx-inline__body">
        <div className="srx-inline__head">
          <Icon name="askAi" size={14} />
          <span className="srx-inline__label">{t("inline.title")}</span>
          <Chip card={card} />
          <button
            type="button"
            className="srx-inline__close"
            title={t("inline.close")}
            aria-label={t("inline.close")}
            onClick={onClose}
          >
            <Icon name="close" size={12} />
          </button>
        </div>
        <div ref={replyRef} className="srx-inline__reply" tabIndex={-1}>
          {reply}
        </div>
      </div>
      <textarea
        ref={inputRef}
        className="srx-inline__input"
        rows={2}
        value={text}
        aria-label={t("inline.input")}
        placeholder={t("inline.placeholder")}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="srx-inline__foot">
        <span>
          <kbd>{t("inline.escKey")}</kbd> {t("inline.closeKey")}
        </span>
      </div>
    </div>
  );
}
