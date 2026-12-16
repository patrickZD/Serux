import { useCallback, useLayoutEffect, useRef, useState, type WheelEvent } from "react";

/** A few pixels short of the end still counts as the end. */
const NEAR = 24;

function distanceFromEnd(el: HTMLElement): number {
  return el.scrollHeight - el.scrollTop - el.clientHeight;
}

/** Saved state for one chat tab so the position survives a switch. */
interface SavedScroll {
  scrollTop: number;
  following: boolean;
  away: boolean;
}

/**
 * Follow the bottom of a growing list only while the person is there
 * (DESIGN.md 3.6.1). Scrolling up stops the following at once; `jump` and a new
 * message of their own start it again. `away` tells the view to show the
 * "jump to latest" button.
 *
 * When `chatKey` is given, the scroll position is saved per key and restored on
 * switch-back (DESIGN.md §3.6.2). A chat with no saved position defaults to
 * sticking to the bottom.
 */
export function useStickToBottom(
  content: unknown,
  ownMessage: unknown,
  chatKey?: string,
) {
  const ref = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [away, setAway] = useState(false);
  // Per-chat saved scroll positions, keyed by chatKey.
  const saved = useRef(new Map<string, SavedScroll>());
  const prevKey = useRef<string | undefined>(chatKey);

  const toEnd = useCallback(() => {
    const el = ref.current;
    if (el !== null) {
      el.scrollTop = el.scrollHeight;
    }
  }, []);

  // Save + restore on chat-key change.
  useLayoutEffect(() => {
    const old = prevKey.current;
    prevKey.current = chatKey;
    if (old === chatKey) return;

    const el = ref.current;
    // Save the outgoing chat.
    if (old !== undefined && el !== null) {
      saved.current.set(old, {
        scrollTop: el.scrollTop,
        following: following.current,
        away,
      });
    }
    // Restore the incoming chat (or default to bottom).
    const entry = chatKey !== undefined ? saved.current.get(chatKey) : undefined;
    if (entry !== undefined) {
      following.current = entry.following;
      setAway(entry.away);
      if (el !== null) el.scrollTop = entry.scrollTop;
    } else {
      following.current = true;
      setAway(false);
      toEnd();
    }
  }, [chatKey, away, toEnd]);

  // The person's own new message always brings the list down.
  useLayoutEffect(() => {
    following.current = true;
    setAway(false);
    toEnd();
  }, [ownMessage, toEnd]);

  useLayoutEffect(() => {
    if (following.current) {
      toEnd();
    }
  }, [content, toEnd]);

  const onScroll = useCallback(() => {
    const el = ref.current;
    if (el !== null) {
      const near = distanceFromEnd(el) <= NEAR;
      following.current = near;
      setAway((prev) => (prev === !near ? prev : !near));
    }
  }, []);

  // A wheel turn upwards stops the following before the scroll event arrives.
  const onWheel = useCallback((e: WheelEvent) => {
    const el = ref.current;
    if (e.deltaY < 0 && el !== null && el.scrollHeight > el.clientHeight + NEAR) {
      following.current = false;
      setAway(true);
    }
  }, []);

  const jump = useCallback(() => {
    following.current = true;
    setAway(false);
    toEnd();
  }, [toEnd]);

  return { ref, away, onScroll, onWheel, jump };
}
