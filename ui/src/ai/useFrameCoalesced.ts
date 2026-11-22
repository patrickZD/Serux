import { useEffect, useLayoutEffect, useRef, useState } from "react";

import type { ChatState } from "./chatState";

/** Changes of shape show at once; only the text of the item already growing waits for the frame. */
function sameShape(a: ChatState, b: ChatState): boolean {
  return (
    a.conversation === b.conversation &&
    a.phase === b.phase &&
    a.growing === b.growing &&
    a.items.length === b.items.length &&
    a.outcome === b.outcome &&
    a.error === b.error &&
    a.usage === b.usage &&
    a.canRetry === b.canRetry
  );
}

/**
 * At most one view update per animation frame while text grows (DESIGN.md 3.6.1).
 * The model sends dozens of deltas a second; drawing each one would stall a long
 * answer. A new item, a phase change or the end of a turn is shown without
 * waiting, so a stop never looks late. The last value always arrives.
 */
export function useFrameCoalesced(chat: ChatState | null): ChatState | null {
  const [shown, setShown] = useState(chat);
  const latest = useRef(chat);
  const frame = useRef<number | null>(null);
  latest.current = chat;

  useLayoutEffect(() => {
    if (chat === shown) {
      return;
    }
    if (chat === null || shown === null || !sameShape(chat, shown) || typeof requestAnimationFrame !== "function") {
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
        frame.current = null;
      }
      setShown(chat);
      return;
    }
    if (frame.current === null) {
      frame.current = requestAnimationFrame(() => {
        frame.current = null;
        setShown(latest.current);
      });
    }
  }, [chat, shown]);

  useEffect(
    () => () => {
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
      }
    },
    [],
  );
  return shown;
}
