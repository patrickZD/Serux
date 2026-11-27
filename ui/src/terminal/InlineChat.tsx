import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";

import { ReferenceCard } from "../ai/ReferenceCard";
import type { ReferenceCard as Card } from "../ai/references";
import { Icon } from "../theme/Icon";

/**
 * The inline chat box under a selected terminal row (AC-177, DESIGN.md 4.14.7,
 * figure 5). This is the shell: the reference card of the selection, a text input
 * and a way to close. The turn, the reply and "move to the sidebar" are T149 and
 * come in through `onSubmit`; while it is not given, Enter does nothing.
 *
 * Every key typed here stops at this box: it must reach neither the terminal nor
 * the window's key handlers, or a letter typed into the box could be sent to the
 * device. The card text is shown as text only (RL-15).
 */
export function InlineChat({
  card,
  onClose,
  onSubmit,
}: {
  card: Card;
  onClose: () => void;
  /** T149 seam: the person's question. Not given until a turn can be made. */
  onSubmit?: (text: string, card: Card) => void;
}) {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState("");

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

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
        <ul className="srx-inline__refs">
          <ReferenceCard card={card} onRemove={onClose} onJump={onClose} />
        </ul>
      </div>
      <textarea
        ref={inputRef}
        className="srx-inline__input"
        rows={1}
        value={text}
        aria-label={t("inline.input")}
        placeholder={t("inline.placeholder")}
        onChange={(event) => setText(event.target.value)}
      />
    </div>
  );
}
