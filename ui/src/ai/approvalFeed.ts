// The approval cards of the window's conversations, by key (ADR-0062 B7, DESIGN.md 4.9.13
// "审批卡片"). The events of every tab arrive on one listener and name their key. When a key's
// stream attaches, the cards still open for it are read again (`ai_open_approvals`), so they
// survive a reload of the window.
import type { AiApi, ConvKey } from "./api";
import {
  applyApproval,
  type ApprovalAnswer,
  type ApprovalCardData,
  type ApprovalEvent,
  type OpenCard,
} from "./approval";

/** Where the feed keeps the cards of each key: the store's views. */
export interface CardShelf {
  get: (key: ConvKey) => readonly ApprovalCardData[];
  set: (key: ConvKey, cards: readonly ApprovalCardData[]) => void;
}

export interface ApprovalFeed {
  /** Listen for cards, unless listening already. */
  start: () => void;
  /** Stop listening; `start` listens again. */
  stop: () => void;
  /** The stream of `key` attached: read its open cards; the reply counts only while `live` says so. */
  reload: (key: ConvKey, live: () => boolean) => void;
  /** The person answered: the card goes, and the answer is sent with the key of its tab. */
  answer: (key: ConvKey, actionId: string, answer: ApprovalAnswer) => void;
}

function cardsOf(open: readonly OpenCard[]): ApprovalCardData[] {
  return open.reduce<ApprovalCardData[]>((cards, card) => applyApproval(cards, { kind: "open", ...card }), []);
}

export function createApprovalFeed(api: AiApi, shelf: CardShelf): ApprovalFeed {
  // What happened to a key's cards while its open cards were being read: applied again over the
  // reply, so a card closed or answered in the meantime does not come back.
  const since = new Map<ConvKey, ApprovalEvent[][]>();
  const note = (key: ConvKey, event: ApprovalEvent) => since.get(key)?.forEach((seen) => seen.push(event));
  const take = (event: ApprovalEvent) => {
    const key = event.key ?? null;
    note(key, event);
    const now = shelf.get(key);
    // A close for a card this window never had (a tab already gone) changes nothing.
    if (event.kind === "closed" && !now.some((c) => c.actionId === event.actionId)) {
      return;
    }
    shelf.set(key, applyApproval(now, event));
  };
  let session: { gone: boolean; off: (() => void) | null } | null = null;
  return {
    start: () => {
      if (session !== null) {
        return;
      }
      const mine: { gone: boolean; off: (() => void) | null } = { gone: false, off: null };
      session = mine;
      api
        .onApproval((event) => !mine.gone && take(event))
        .then((off) => (mine.gone ? off() : (mine.off = off)))
        .catch(() => undefined);
    },
    stop: () => {
      if (session !== null) {
        session.gone = true;
        session.off?.();
        session = null;
      }
    },
    reload: (key, live) => {
      const seen: ApprovalEvent[] = [];
      since.set(key, [...(since.get(key) ?? []), seen]);
      const done = () => {
        const rest = (since.get(key) ?? []).filter((s) => s !== seen);
        if (rest.length === 0) {
          since.delete(key);
        } else {
          since.set(key, rest);
        }
      };
      api
        .openApprovals(key)
        .then((open) => {
          done();
          if (live()) {
            shelf.set(key, seen.reduce<ApprovalCardData[]>((cards, e) => applyApproval(cards, e), cardsOf(open)));
          }
        })
        // Without the list the window keeps the cards the events brought.
        .catch(done);
    },
    answer: (key, actionId, answer) => {
      note(key, { kind: "closed", actionId, key });
      shelf.set(key, shelf.get(key).filter((c) => c.actionId !== actionId));
      void api.answerApproval(key, actionId, answer).catch(() => undefined);
    },
  };
}
