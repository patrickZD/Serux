// The approval card of a command that needs the person (DESIGN.md 3.2, AC-167).
// Mirrors `ApprovalEvent` and `AnswerIn` of `src-tauri/src/ai_approval.rs`.

/** The levels a card can carry; anything else is shown as `U`. */
export const LEVELS = ["R0", "R1", "R2", "U"] as const;

/** What one card shows. The nonce is for the backend only and is never displayed. */
export interface ApprovalCardData {
  actionId: string;
  nonce: string;
  /** The model's id of the call the card belongs to; the step row of that call waits on it. */
  callId: string;
  /** The connection id; the window turns it into the tab name. */
  connection: string;
  /** `exec`, `terminal` or `serial`. */
  channel: string;
  /** `R0`, `R1`, `R2` or `U`. */
  risk: string;
  /** Needs the acknowledgement ticked (R2). */
  strong: boolean;
  command: string;
  purpose: string;
  expectedEffect: string;
  rollback: string | null;
  /** The terminal holds input the person has not sent. */
  dirty: boolean;
  /** Offer the "ask no more" choices: a command that is not R2. */
  canRemember: boolean;
  /**
   * The name of the device the card acts on, only when the connection was linked from another
   * tab with `@` (ADR-0069): the card then says it is cross-device. Absent otherwise.
   */
  linkedDevice?: string | null;
}

/**
 * A card as the backend sends it (`OpenCard`): with the key of the tab it belongs to, a
 * connection id, or `null` for the general conversation (ADR-0062 B7), and the chat handle
 * within the tab (T173).
 */
export type OpenCard = { key: string | null; chat: number | null } & ApprovalCardData;

export type ApprovalEvent =
  | ({ kind: "open" } & OpenCard)
  | { kind: "closed"; actionId: string; key: string | null };

/** How far a "don't ask again" reaches. Never offered on an R2 card. */
export type Remember = "session" | "device";

export type ApprovalAnswer =
  | {
      kind: "approve";
      nonce: string;
      acknowledged: boolean;
      /** The command as the person changed it; `null` when unchanged. */
      edited: string | null;
      remember?: Remember;
    }
  | { kind: "reject"; reason: string };

/** The open cards after `event`. A card with the same action replaces the old one. */
export function applyApproval(cards: readonly ApprovalCardData[], event: ApprovalEvent): ApprovalCardData[] {
  if (event.kind === "closed") {
    return cards.filter((c) => c.actionId !== event.actionId);
  }
  const card: ApprovalCardData = {
    actionId: event.actionId,
    nonce: event.nonce,
    callId: event.callId,
    connection: event.connection,
    channel: event.channel,
    risk: event.risk,
    strong: event.strong,
    command: event.command,
    purpose: event.purpose,
    expectedEffect: event.expectedEffect,
    rollback: event.rollback,
    dirty: event.dirty,
    canRemember: event.canRemember,
    linkedDevice: event.linkedDevice ?? null,
  };
  const at = cards.findIndex((c) => c.actionId === card.actionId);
  if (at < 0) {
    return [...cards, card];
  }
  return cards.map((c, i) => (i === at ? card : c));
}
