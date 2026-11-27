import { useCallback, useEffect, useMemo, useState } from "react";

import type { AiApi } from "./api";
import { applyApproval, type ApprovalAnswer, type ApprovalCardData } from "./approval";

export interface Approvals {
  cards: readonly ApprovalCardData[];
  /** The calls whose card is open: their step rows say they wait for the person. */
  awaitingCalls: ReadonlySet<string>;
  answer: (actionId: string, answer: ApprovalAnswer) => void;
}

/**
 * The cards that wait for the person. A card stays until it is answered or the
 * backend closes it (stop); it never leaves by itself (DESIGN.md 3.2).
 */
export function useApprovals(api: AiApi): Approvals {
  const [cards, setCards] = useState<ApprovalCardData[]>([]);
  useEffect(() => {
    let off: (() => void) | null = null;
    let gone = false;
    void api.onApproval((event) => setCards((now) => applyApproval(now, event))).then((un) => {
      if (gone) {
        un();
      } else {
        off = un;
      }
    });
    return () => {
      gone = true;
      off?.();
    };
  }, [api]);
  const answer = useCallback(
    (actionId: string, a: ApprovalAnswer) => {
      setCards((now) => now.filter((c) => c.actionId !== actionId));
      void api.answerApproval(actionId, a).catch(() => undefined);
    },
    [api],
  );
  const awaitingCalls = useMemo(() => new Set(cards.map((c) => c.callId)), [cards]);
  return { cards, awaitingCalls, answer };
}
