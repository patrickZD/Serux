import { useCallback, useState } from "react";

import type { ReferenceCard } from "./references";

/** A request to a terminal to show a quoted row; `nonce` makes a repeat of the same card a new request. */
export interface JumpRequest {
  connection: string;
  text: string;
  atMs: number | null;
  rows: number;
  nonce: number;
}

/** The same piece of the record, quoted twice, is one card. */
const same = (a: ReferenceCard, b: ReferenceCard) =>
  a.connection === b.connection && a.fromLine === b.fromLine && a.count === b.count;

/**
 * The cards waiting for the next message, kept by the app so they stay when the
 * tab changes. Cards are numbers and short text about the record; no terminal
 * byte comes here (ADR-0013).
 */
export function useReferences(opts: {
  /** Open the sidebar if it is folded. */
  reveal: () => void;
  hasConnection: (connection: string) => boolean;
  /** Show the tab of this connection. */
  select: (connection: string) => void;
}) {
  const { reveal, hasConnection, select } = opts;
  const [cards, setCards] = useState<ReferenceCard[]>([]);
  const [focusInput, setFocusInput] = useState(false);
  const [jump, setJump] = useState<JumpRequest | null>(null);

  /** Ask AI puts the cursor in the box; Send to chat does not, and never touches the draft. */
  const add = useCallback(
    (card: ReferenceCard, focus: boolean) => {
      setCards((now) => [...now.filter((c) => !same(c, card)), card]);
      reveal();
      if (focus) {
        setFocusInput(true);
      }
    },
    [reveal],
  );

  /** `false` when the card's connection is not open any more. */
  const goTo = useCallback(
    (card: ReferenceCard): boolean => {
      if (!hasConnection(card.connection)) {
        return false;
      }
      select(card.connection);
      const at = Date.parse(card.fromTime);
      setJump((prev) => ({
        connection: card.connection,
        text: card.firstRow,
        atMs: Number.isNaN(at) ? null : at,
        rows: card.lines.length,
        nonce: (prev?.nonce ?? 0) + 1,
      }));
      return true;
    },
    [hasConnection, select],
  );

  const focusDone = useCallback(() => setFocusInput(false), []);
  return { cards, setCards, add, goTo, jump, focusInput, focusDone };
}
