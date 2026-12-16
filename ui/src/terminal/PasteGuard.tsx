import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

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

/** The "control picture" block: U+2400 + code for 0x00..0x1f, U+2421 for DEL. */
const PICTURE_BASE = 0x2400;
const PICTURE_DEL = 0x2421;

function isHiddenControl(code: number): boolean {
  return (code < 0x20 && code !== 0x09 && code !== 0x0a && code !== 0x0d) || code === 0x7f;
}

/**
 * Control characters other than line breaks and tab are shown as their control picture (such
 * as `␃` for Ctrl-C), one cell each, so none is invisible in the box and the edited text can be
 * turned back into the real bytes (`restored`).
 */
function visible(text: string): string {
  let out = "";
  for (const ch of text) {
    const code = ch.charCodeAt(0);
    out += isHiddenControl(code) ? String.fromCharCode(code === 0x7f ? PICTURE_DEL : PICTURE_BASE + code) : ch;
  }
  return out;
}

/** The inverse of `visible`: the control pictures become the control characters again. */
function restored(text: string): string {
  let out = "";
  for (const ch of text) {
    const code = ch.charCodeAt(0);
    if (code === PICTURE_DEL) {
      out += "\u007f";
    } else if (code >= PICTURE_BASE && code < PICTURE_BASE + 0x20 && isHiddenControl(code - PICTURE_BASE)) {
      out += String.fromCharCode(code - PICTURE_BASE);
    } else {
      out += ch;
    }
  }
  return out;
}

/**
 * Asks before a multi-line paste is sent to a serial device, and lets the person fix the text
 * first. The text sits in a plain `<textarea>`, so pasted markup is never interpreted (RL-15).
 * What is in the box when "Send" is pressed is what is sent. Cancel has the focus when it
 * opens, so a stray Enter does not send.
 */
export function PasteGuard({
  text,
  onConfirm,
  onCancel,
}: {
  text: string;
  onConfirm: (text: string) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const cancelRef = useRef<HTMLButtonElement>(null);
  const [draft, setDraft] = useState(() => visible(text));

  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  return (
    <div
      className="srx-paste"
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
      <p>{t("paste.lines", { n: lineCount(draft) })}</p>
      <textarea
        data-testid="paste-edit"
        className="srx-paste__edit"
        aria-label={t("paste.edit")}
        value={draft}
        spellCheck={false}
        wrap="off"
        onChange={(e) => setDraft(e.target.value)}
      />
      <div className="srx-paste__act">
        <button type="button" ref={cancelRef} onClick={onCancel}>
          {t("paste.cancel")}
        </button>
        <button type="button" disabled={draft === ""} onClick={() => onConfirm(restored(draft))}>
          {t("paste.send")}
        </button>
      </div>
    </div>
  );
}
