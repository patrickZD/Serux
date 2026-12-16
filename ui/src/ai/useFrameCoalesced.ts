import { useEffect, useRef, useState } from "react";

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
 *
 * Shape changes are returned immediately (no state update needed: the render sees
 * `chat` directly). Only same-shape text growth is throttled through rAF. This
 * avoids calling `setState` inside a layout effect, which counts as a nested
 * update and trips "Maximum update depth exceeded" when the store delivers a
 * burst of events.
 */
export function useFrameCoalesced(chat: ChatState | null): ChatState | null {
  // `shown` only tracks the last rAF-delivered text snapshot; shape changes bypass it.
  const [shown, setShown] = useState(chat);
  const latest = useRef(chat);
  const frame = useRef<number | null>(null);
  latest.current = chat;

  // Schedule a rAF when the text grows but the shape is stable.
  useEffect(() => {
    if (
      chat !== null &&
      shown !== null &&
      chat !== shown &&
      sameShape(chat, shown) &&
      typeof requestAnimationFrame === "function"
    ) {
      if (frame.current === null) {
        frame.current = requestAnimationFrame(() => {
          frame.current = null;
          setShown((prev) => (latest.current === prev ? prev : latest.current));
        });
      }
    } else {
      // Shape changed or went null: cancel any pending throttle so the next rAF
      // picks up from the new baseline.
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
        frame.current = null;
      }
      setShown(chat);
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

  // Shape changes are returned directly so the caller never sees a stale shape.
  if (chat === null || shown === null || !sameShape(chat, shown)) {
    return chat;
  }
  return shown;
}
