import { useMemo } from "react";

import type { ApprovalAnswer, ApprovalCardData } from "./approval";
import type { Conversation } from "./useConversation";

export interface Approvals {
  cards: readonly ApprovalCardData[];
  /** The calls whose card is open: their step rows say they wait for the person. */
  awaitingCalls: ReadonlySet<string>;
  answer: (actionId: string, answer: ApprovalAnswer) => void;
}

/**
 * The cards that wait for the person in the conversation shown. The window's store keeps the
 * cards of every tab by key (ADR-0062 B7); the panel lists the shown key's only, and an answer
 * goes with that key. A card stays until it is answered or the backend closes it (stop); it
 * never leaves by itself (DESIGN.md 3.2).
 */
export function useApprovals(conv: Pick<Conversation, "approvals" | "answerApproval">): Approvals {
  const cards = conv.approvals;
  const awaitingCalls = useMemo(() => new Set(cards.map((c) => c.callId)), [cards]);
  return { cards, awaitingCalls, answer: conv.answerApproval };
}
