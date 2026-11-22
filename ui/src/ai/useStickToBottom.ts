import { useCallback, useLayoutEffect, useRef, useState, type WheelEvent } from "react";

/** A few pixels short of the end still counts as the end. */
const NEAR = 24;

function distanceFromEnd(el: HTMLElement): number {
  return el.scrollHeight - el.scrollTop - el.clientHeight;
}

/**
 * Follow the bottom of a growing list only while the person is there
 * (DESIGN.md 3.6.1). Scrolling up stops the following at once; `jump` and a new
 * message of their own start it again. `away` tells the view to show the
 * "jump to latest" button.
 */
export function useStickToBottom(content: unknown, ownMessage: unknown) {
  const ref = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [away, setAway] = useState(false);

  const toEnd = useCallback(() => {
    const el = ref.current;
    if (el !== null) {
      el.scrollTop = el.scrollHeight;
    }
  }, []);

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
      setAway(!near);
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
