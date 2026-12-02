import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import { fileNameFor, pasteCommand, type PasteBlocked } from "./codeBlock";
import { useCodeActions, useHolder } from "./codeActions";

// "Paste into terminal" and "Download" of a code block (T158, DESIGN.md 3.6.6, figure 5). Each is
// an icon button named by its label; a button that cannot be used says why in its tooltip.

type Note = "pasted" | "pasteFailed" | "saved" | "saveFailed" | null;
const NOTE_MS = 1600;

/** Why paste is unavailable now, or `null`. The backend refuses it too while the AI holds the line. */
function blockedReason(
  connectionId: string | null,
  holder: string | null,
  choice: ReturnType<typeof pasteCommand>,
): PasteBlocked | "no_terminal" | "ai_holds" | null {
  if (connectionId === null) {
    return "no_terminal";
  }
  if ("blocked" in choice) {
    return choice.blocked;
  }
  return holder !== null && holder !== "user" ? "ai_holds" : null;
}

function useNote(): [Note, (n: Note) => void] {
  const [note, setNote] = useState<Note>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current !== null) {
        clearTimeout(timer.current);
      }
    },
    [],
  );
  const show = (n: Note) => {
    if (timer.current !== null) {
      clearTimeout(timer.current);
    }
    setNote(n);
    timer.current = n === null ? null : setTimeout(() => setNote(null), NOTE_MS);
  };
  return [note, show];
}

export function CodeButtons({ lang, text }: { lang: string; text: string }) {
  const { t } = useTranslation();
  const { connectionId, api } = useCodeActions();
  const holder = useHolder(connectionId, api);
  const [note, show] = useNote();
  const choice = pasteCommand(text);
  const reason = blockedReason(connectionId, holder, choice);
  const paste = async () => {
    if (!("command" in choice)) {
      return;
    }
    try {
      await api.paste(connectionId ?? "", choice.command);
      show("pasted");
    } catch {
      show("pasteFailed");
    }
  };
  const save = async () => {
    try {
      // A closed dialog is not an error: nothing was written and nothing is said.
      show((await api.save(text, fileNameFor(lang))) ? "saved" : null);
    } catch {
      show("saveFailed");
    }
  };
  const pasteLabel = t("ai.code.paste");
  return (
    <>
      <span aria-live="polite" className="srx-md__codenote">
        {note === null ? "" : t(`ai.code.note.${note}`)}
      </span>
      <button
        type="button"
        className="srx-md__copy"
        disabled={reason !== null}
        title={reason === null ? pasteLabel : t(`ai.code.blocked.${reason}`)}
        aria-label={reason === null ? pasteLabel : `${pasteLabel}, ${t(`ai.code.blocked.${reason}`)}`}
        onClick={() => void paste()}
      >
        <Icon name="ssh" size={12} />
      </button>
      <button
        type="button"
        className="srx-md__copy"
        title={t("ai.code.download")}
        aria-label={t("ai.code.download")}
        onClick={() => void save()}
      >
        <Icon name="download" size={12} />
      </button>
    </>
  );
}
