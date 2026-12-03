import { useCallback, useState } from "react";

import { sameCard, type ReferenceCard } from "./references";

/** A request to a terminal to show a quoted row; `nonce` makes a repeat of the same card a new request. */
export interface JumpRequest {
  connection: string;
  text: string;
  atMs: number | null;
  rows: number;
  nonce: number;
}

/** The same piece, quoted twice, is one card (`sameCard`). */
const same = sameCard;

/** Where the cards live when they are not the hook's own: the shown conversation's in the window's store. */
export interface CardList {
  get: () => readonly ReferenceCard[];
  set: (next: ReferenceCard[]) => void;
}

/**
 * The cards waiting for the next message, and the requests that go with them
 * (open the sidebar, focus the box, jump to the quoted row). Cards are numbers
 * and short text about the record; no terminal byte comes here (ADR-0013).
 */
export function useReferences(opts: {
  /** Open the sidebar if it is folded. */
  reveal: () => void;
  hasConnection: (connection: string) => boolean;
  /** Show the tab of this connection. */
  select: (connection: string) => void;
  /** The list a new card goes to; the hook keeps one of its own when absent. */
  list?: CardList;
}) {
  const { reveal, hasConnection, select, list } = opts;
  const [cards, setCards] = useState<ReferenceCard[]>([]);
  const [focusInput, setFocusInput] = useState(false);
  const [jump, setJump] = useState<JumpRequest | null>(null);

  /** Ask AI puts the cursor in the box; Send to chat does not, and never touches the draft. */
  const add = useCallback(
    (card: ReferenceCard, focus: boolean) => {
      const withCard = (now: readonly ReferenceCard[]) => [...now.filter((c) => !same(c, card)), card];
      if (list === undefined) {
        setCards(withCard);
      } else {
        list.set(withCard(list.get()));
      }
      reveal();
      if (focus) {
        setFocusInput(true);
      }
    },
    [reveal, list],
  );

  /** Show the tab and ask it to find a row; `false` when the connection is not open any more. */
  const request = useCallback(
    (connection: string, text: string, atMs: number | null, rows: number): boolean => {
      if (!hasConnection(connection)) {
        return false;
      }
      select(connection);
      setJump((prev) => ({ connection, text, atMs, rows, nonce: (prev?.nonce ?? 0) + 1 }));
      return true;
    },
    [hasConnection, select],
  );

  /** `false` when the card's connection is not open any more. */
  const goTo = useCallback(
    (card: ReferenceCard): boolean => {
      const at = Date.parse(card.fromTime);
      return request(card.connection, card.firstRow, Number.isNaN(at) ? null : at, card.lines.length);
    },
    [request],
  );

  /**
   * The task timeline's "Go to terminal": only the command text is known, no time and no record
   * line, so the newest row that holds it is taken (`findJumpLine` without a time).
   */
  const goToText = useCallback(
    (connection: string, text: string): boolean => request(connection, text, null, 1),
    [request],
  );

  const focusDone = useCallback(() => setFocusInput(false), []);
  return { cards, setCards, add, goTo, goToText, jump, focusInput, focusDone };
}
