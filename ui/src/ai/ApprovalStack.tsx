import { useCallback, useEffect, useState } from "react";

import type { AiApi } from "./api";
import { ApprovalCard } from "./ApprovalCard";
import { applyApproval, type ApprovalAnswer, type ApprovalCardData } from "./approval";

/**
 * The cards that wait for the person, above the box. A card stays until it is
 * answered or the backend closes it (stop); it never leaves by itself. The key
 * is the nonce, so a card shown again after an edit raised the risk starts with
 * a fresh tick box (DESIGN.md 3.2).
 */
export function ApprovalStack({
  api,
  connectionName,
}: {
  api: AiApi;
  /** The tab name of a connection; `null` when it has no open tab. */
  connectionName?: (id: string) => string | null;
}) {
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
  if (cards.length === 0) {
    return null;
  }
  return (
    <div className="srx-ai__ap-stack">
      {cards.map((card) => (
        <ApprovalCard
          key={`${card.actionId}:${card.nonce}`}
          card={card}
          target={connectionName?.(card.connection) ?? undefined}
          onAnswer={answer}
        />
      ))}
    </div>
  );
}
