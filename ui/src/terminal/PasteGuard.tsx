import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";

import { useDraggable } from "../theme/useDraggable";

/** Most characters of the pasted text shown in the confirmation. */
const PREVIEW_CHARS = 500;

const LINE_BREAK = /\r\n|\r|\n/;

/** The text without one trailing line ending, which a normal one-line paste has. */
function withoutTrailingBreak(text: string): string {
  return text.replace(/(\r\n|\r|\n)$/, "");
}

/**
 * True when pasting would send more than one Enter (F-TERM-03). One line with
 * its ending is an ordinary paste; anything with a line break left after that
 * runs several commands at once and is confirmed first.
 */
export function needsConfirmation(text: string): boolean {
  return LINE_BREAK.test(withoutTrailingBreak(text));
}

function lineCount(text: string): number {
  return withoutTrailingBreak(text).split(LINE_BREAK).length;
}

/** Control characters other than line breaks and tab are shown as `\xNN`. */
function visible(text: string): string {
  let out = "";
  for (const ch of text) {
    const code = ch.charCodeAt(0);
    const control = (code < 0x20 && code !== 0x09 && code !== 0x0a && code !== 0x0d) || code === 0x7f;
    out += control ? `\\x${code.toString(16).toUpperCase().padStart(2, "0")}` : ch;
  }
  return out;
}

/**
 * Asks before a multi-line paste is sent to a serial device. The preview is
 * plain text in a text node, so pasted markup is never interpreted (RL-15).
 * Cancel has the focus when it opens, so a stray Enter does not send.
 */
export function PasteGuard({
  text,
  onConfirm,
  onCancel,
}: {
  text: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const cancelRef = useRef<HTMLButtonElement>(null);
  // Held anywhere but the preview and the buttons, it moves (DESIGN.md 3.1.12),
  // so the lines under it can be read before deciding.
  const drag = useDraggable();

  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  const preview = visible(text.slice(0, PREVIEW_CHARS));
  const cut = text.length > PREVIEW_CHARS;

  return (
    <div
      className="srx-paste"
      ref={drag.cardRef}
      style={drag.cardStyle}
      {...drag.handleProps}
      role="dialog"
      aria-modal="true"
      aria-label={t("paste.title")}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          onCancel();
        }
      }}
    >
      <h2>{t("paste.title")}</h2>
      <p>{t("paste.lines", { n: lineCount(text) })}</p>
      <pre data-testid="paste-preview" className="srx-paste__pre">
        {preview}
        {cut ? "…" : ""}
      </pre>
      <div className="srx-paste__act">
        <button type="button" ref={cancelRef} onClick={onCancel}>
          {t("paste.cancel")}
        </button>
        <button type="button" onClick={onConfirm}>
          {t("paste.send")}
        </button>
      </div>
    </div>
  );
}
