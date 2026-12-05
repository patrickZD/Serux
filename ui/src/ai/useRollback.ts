import { useCallback, useEffect, useRef, useState } from "react";

import type { ChatState } from "./chatState";
import type { CheckpointApi, Impact } from "./checkpointApi";
import { foldFrom, pairUserMessages, type SkippedGroup } from "./skipped";
import type { Conversation } from "./useConversation";

/** The popover of one user message. */
export interface RollbackOpen {
  itemId: number;
  checkpointId: string;
  /** `null` until the numbers arrive. */
  impact: Impact | null;
  busy: boolean;
  failed: boolean;
}

export interface Rollback {
  /** The checkpoint of each user message, by item id. */
  points: ReadonlyMap<number, string>;
  open: RollbackOpen | null;
  groups: readonly SkippedGroup[];
  /** The text of the message that was rolled back to, for the box; the number tells a new one. */
  prefill: { text: string; id: number } | null;
  show: (itemId: number) => void;
  close: () => void;
  confirm: () => Promise<void>;
  /** Roll back to the last user message in one click (stop-then-edit). */
  editLast: (() => Promise<void>) | null;
}

function userCount(chat: ChatState | null): number {
  return chat?.items.filter((x) => x.kind === "user").length ?? 0;
}

/**
 * The rollback dialog of the open conversation (AC-182). The list of
 * checkpoints is read again when a message is added or a turn ends. A rollback
 * stops the turn first: the backend refuses while one runs (`busy`).
 */
export function useRollback(api: CheckpointApi, conv: Conversation): Rollback {
  const chat = conv.chat;
  const conversation = chat?.conversation ?? null;
  const [points, setPoints] = useState<ReadonlyMap<number, string>>(new Map());
  const [open, setOpen] = useState<RollbackOpen | null>(null);
  const [groups, setGroups] = useState<readonly SkippedGroup[]>([]);
  const [prefill, setPrefill] = useState<{ text: string; id: number } | null>(null);
  const latest = useRef({ chat, conv });
  latest.current = { chat, conv };
  const users = userCount(chat);
  const idle = chat?.phase === "idle";

  const refresh = useCallback(async () => {
    const now = latest.current.chat;
    if (now === null || now.conversation === null) {
      setPoints(new Map());
      return;
    }
    try {
      const list = await api.list(latest.current.conv.convKey, now.conversation);
      const cur = latest.current.chat;
      // A newer state may have arrived while the list was read.
      if (cur !== null && cur.conversation === now.conversation) {
        setPoints(pairUserMessages(cur.items, list));
      }
    } catch {
      setPoints(new Map());
    }
  }, [api]);

  useEffect(() => {
    void refresh();
  }, [refresh, conversation, users, idle]);

  // Another conversation has its own folds.
  useEffect(() => {
    setGroups([]);
    setOpen(null);
  }, [conversation]);

  const show = useCallback(
    (itemId: number) => {
      const checkpointId = points.get(itemId);
      const id = latest.current.chat?.conversation;
      if (checkpointId === undefined || id === null || id === undefined) {
        return;
      }
      setOpen({ itemId, checkpointId, impact: null, busy: false, failed: false });
      api
        .impact(latest.current.conv.convKey, id, checkpointId)
        .then((impact) =>
          setOpen((o) => (o !== null && o.checkpointId === checkpointId ? { ...o, impact } : o)),
        )
        .catch(() =>
          setOpen((o) => (o !== null && o.checkpointId === checkpointId ? { ...o, failed: true } : o)),
        );
    },
    [api, points],
  );

  const close = useCallback(() => setOpen(null), []);

  const confirm = useCallback(async () => {
    if (open === null || open.busy || open.impact === null) {
      return;
    }
    setOpen({ ...open, busy: true, failed: false });
    try {
      if (latest.current.conv.running) {
        await latest.current.conv.stop();
      }
      // What the window shows now: the stop may have added items.
      const now = latest.current.chat;
      const id = now?.conversation;
      if (now === null || id === null || id === undefined) {
        throw new Error("no conversation");
      }
      const from = now.items.findIndex((x) => x.itemId === open.itemId);
      const message = now.items[from];
      if (from < 0 || message === undefined) {
        throw new Error("message gone");
      }
      await api.rollback(latest.current.conv.convKey, id, open.checkpointId);
      setGroups((g) => foldFrom(g, now.items, from));
      if (message.kind === "user") {
        setPrefill((p) => ({ text: message.text, id: (p?.id ?? 0) + 1 }));
      }
      setOpen(null);
    } catch {
      setOpen((o) => (o === null ? o : { ...o, busy: false, failed: true }));
    }
  }, [api, open]);

  // Roll back to the last user message without the two-step popover. Available
  // only when the turn stopped and the last user message has a checkpoint.
  const editLast = useCallback(async () => {
    const now = latest.current.chat;
    const id = now?.conversation;
    if (now === null || id === null || id === undefined) {
      return;
    }
    const lastUser = [...now.items].reverse().find((x) => x.kind === "user");
    if (lastUser === undefined) {
      return;
    }
    const cpId = points.get(lastUser.itemId);
    if (cpId === undefined) {
      return;
    }
    const from = now.items.findIndex((x) => x.itemId === lastUser.itemId);
    if (from < 0) {
      return;
    }
    await api.rollback(latest.current.conv.convKey, id, cpId);
    setGroups((g) => foldFrom(g, now.items, from));
    setPrefill((p) => ({ text: lastUser.text, id: (p?.id ?? 0) + 1 }));
  }, [api, points]);

  const canEditLast = idle && chat?.outcome === "stopped" && (() => {
    const lastUser = chat?.items ? [...chat.items].reverse().find((x) => x.kind === "user") : undefined;
    return lastUser !== undefined && points.has(lastUser.itemId);
  })();

  return { points, open, groups, prefill, show, close, confirm, editLast: canEditLast ? editLast : null };
}
