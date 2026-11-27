import type { Terminal } from "@xterm/xterm";
import { useCallback, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import {
  checkQuote,
  locateSelection,
  quoteCard,
  type LocateFailure,
  type QuoteFailure,
  type ReferenceCard,
} from "../ai/references";
import type { RecordApi } from "../export/api";
import { copyText } from "./clipboard";
import { timeForLine, type Stamp } from "./lineTimes";
import type { BarSelection } from "./useSelectionBar";

/** What the bar's buttons need from the panel. */
export interface QuoteDeps {
  termRef: RefObject<Terminal | null>;
  connectionId: string;
  records: RecordApi;
  /** Only a connection the app opened has a session record. */
  recording: boolean;
  /** The tab name of a local terminal, which has no record: its card is made from the text (DESIGN.md 4.17.4). */
  localLabel?: string;
  stamps: readonly Stamp[];
  selection: BarSelection | null;
  onReference?: (card: ReferenceCard, focusInput: boolean) => void;
  /**
   * "Ask AI" opens the inline chat under the selection instead of putting the card in the
   * sidebar (AC-177). `endLine` is the buffer line of the last selected row. Without it,
   * "Ask AI" hands the card to `onReference` as before.
   */
  onInline?: (card: ReferenceCard, endLine: number) => void;
  setHint: (text: string | null) => void;
  hide: () => void;
  note: (text: string) => void;
}

const QUOTE_KEY: Record<QuoteFailure, string> = {
  empty: "selbar.emptyQuote",
  too_long: "selbar.tooLong",
  too_big: "selbar.tooBig",
};

const REASON_KEY: Record<LocateFailure, string> = {
  too_long: "selbar.tooLong",
  empty: "selbar.cannotLocate",
  no_session: "selbar.cannotLocate",
  no_hit: "selbar.cannotLocate",
  too_many: "selbar.tooManyMatches",
  mismatch: "selbar.cannotLocate",
  ambiguous: "selbar.tooManyMatches",
  failed: "selbar.readFailed",
};

/**
 * The three buttons of the bar. A reference is only made when the selected text
 * is found in the session record exactly; otherwise a sentence says so and no
 * line number is guessed (F-CTX-03, DESIGN.md 4.14.7).
 *
 * A local terminal has no record. Its card is the selected text itself, within
 * the backend's limits (200 lines, 64 KB); over them, a sentence says so.
 */
export function useQuoteActions(d: QuoteDeps) {
  const { t } = useTranslation();
  const { termRef, connectionId, records, recording, localLabel, stamps, selection, onReference, onInline, setHint, hide, note } =
    d;

  const quote = useCallback(
    async (focusInput: boolean) => {
      const term = termRef.current;
      if (selection === null || term === null || onReference === undefined) {
        return;
      }
      const deliver = (card: ReferenceCard) =>
        focusInput && onInline !== undefined ? onInline(card, selection.lastLine) : onReference(card, focusInput);
      if (localLabel !== undefined) {
        const failure = checkQuote(selection.text);
        if (failure !== null) {
          setHint(t(QUOTE_KEY[failure]));
          return;
        }
        deliver(quoteCard(connectionId, localLabel, selection.text));
        hide();
        term.clearSelection();
        return;
      }
      if (!recording) {
        setHint(t("selbar.cannotLocate"));
        return;
      }
      const ms = timeForLine(stamps, selection.firstLine);
      const found = await locateSelection(records, connectionId, selection.text, ms);
      if (!found.ok) {
        setHint(t(REASON_KEY[found.reason]));
        return;
      }
      deliver(found.card);
      hide();
      term.clearSelection();
    },
    [termRef, selection, onReference, onInline, recording, localLabel, stamps, records, connectionId, setHint, hide, t],
  );

  /** Same as the right-click menu: copy, then drop the selection. */
  const copy = useCallback(() => {
    const term = termRef.current;
    if (term === null) {
      return;
    }
    void copyText(term.getSelection()).then((ok) => {
      if (ok) {
        term.clearSelection();
      } else {
        note(t("selbar.copyFailed"));
      }
    });
  }, [termRef, note, t]);

  return { ask: () => void quote(true), send: () => void quote(false), copy };
}
