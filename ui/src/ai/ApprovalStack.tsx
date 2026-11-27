import { ApprovalCard } from "./ApprovalCard";
import type { Approvals } from "./useApprovals";

/**
 * The cards that wait for the person, above the box. The key is the nonce, so a
 * card shown again after an edit raised the risk starts with a fresh tick box
 * (DESIGN.md 3.2).
 */
export function ApprovalStack({
  approvals,
  connectionName,
}: {
  approvals: Approvals;
  /** The tab name of a connection; `null` when it has no open tab. */
  connectionName?: (id: string) => string | null;
}) {
  if (approvals.cards.length === 0) {
    return null;
  }
  return (
    <div className="srx-ai__ap-stack">
      {approvals.cards.map((card) => (
        <ApprovalCard
          key={`${card.actionId}:${card.nonce}`}
          card={card}
          target={connectionName?.(card.connection) ?? undefined}
          onAnswer={approvals.answer}
        />
      ))}
    </div>
  );
}
