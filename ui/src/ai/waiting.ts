import { useEffect, useState } from "react";

import type { ChatState } from "./chatState";

/** How long a turn may show no new text before the status says it is waiting for the model. */
export const WAITING_AFTER_MS = 5000;

/**
 * A fingerprint of what the model has produced so far in the turn. It changes with every word
 * that arrives, so a stretch with the same fingerprint is a stretch with no reply.
 */
export function progressOf(chat: ChatState | null): string {
  if (chat === null) {
    return "";
  }
  const last = chat.items[chat.items.length - 1];
  if (last === undefined) {
    return `${chat.phase}:0`;
  }
  const size =
    last.kind === "assistant" ? last.text.length : last.kind === "reasoning" ? last.summary.length : 0;
  return `${chat.phase}:${chat.items.length}:${last.itemId}:${size}`;
}

/**
 * Whether the turn is answering but nothing has come back for `WAITING_AFTER_MS`. The request
 * may still be on its way (connecting, the model queued, a retry after a broken stream), and
 * "Answering" would say something that is not true yet. It says nothing about a failure: the
 * turn ends by itself when the stream idles out.
 */
export function useWaitingForModel(chat: ChatState | null, after: number = WAITING_AFTER_MS): boolean {
  const streaming = chat?.phase === "streaming";
  const progress = progressOf(chat);
  const [quiet, setQuiet] = useState<string | null>(null);
  useEffect(() => {
    if (!streaming) {
      setQuiet(null);
      return undefined;
    }
    setQuiet(null);
    const timer = setTimeout(() => setQuiet(progress), after);
    return () => clearTimeout(timer);
  }, [streaming, progress, after]);
  return streaming && quiet === progress;
}
