import { useCallback, useEffect, useRef, useState, type CSSProperties, type MouseEvent, type RefObject } from "react";

/** What a press on these starts: their own action, never a move. */
const NOT_A_HANDLE = "button, input, select, textarea, a, label, pre, [contenteditable], [data-no-drag]";

/** Class put on <html> while a dialog moves, so nothing under the pointer is selected. */
export const DRAGGING_CLASS = "srx-dragging";

interface Offset {
  x: number;
  y: number;
}

export interface Draggable<T extends HTMLElement> {
  /** Put on the dialog card: it is the thing that moves. */
  cardRef: RefObject<T | null>;
  /** Put on the card. `translate` is used, so a card's own `transform` is kept. */
  cardStyle: CSSProperties | undefined;
  /** Spread on the part that is held to move the card, usually its header. */
  handleProps: { "data-drag-handle": ""; onMouseDown: (event: MouseEvent) => void };
}

/** How far the card may move each way and stay wholly inside the window. */
function limits(card: HTMLElement, base: Offset) {
  const r = card.getBoundingClientRect();
  const w = window.innerWidth;
  const h = window.innerHeight;
  const span = (low: number, high: number, at: number): [number, number] =>
    // A card larger than the window cannot be kept inside it: it stays put.
    low > high ? [at, at] : [low, high];
  return {
    x: span(base.x - r.left, base.x + (w - r.right), base.x),
    y: span(base.y - r.top, base.y + (h - r.bottom), base.y),
  };
}

const clamp = (v: number, [low, high]: [number, number]) => Math.min(high, Math.max(low, v));

/**
 * A dialog that can be moved by holding its header (DESIGN.md 3.1.12). The card
 * stays wholly inside the window. A new size of the window puts it back where
 * it started, since the old place may be outside the new window.
 */
export function useDraggable<T extends HTMLElement = HTMLDivElement>(): Draggable<T> {
  const cardRef = useRef<T | null>(null);
  const [offset, setOffset] = useState<Offset>({ x: 0, y: 0 });
  const offsetRef = useRef(offset);
  offsetRef.current = offset;
  const stopRef = useRef<(() => void) | null>(null);

  useEffect(() => {
    const recenter = () => setOffset({ x: 0, y: 0 });
    window.addEventListener("resize", recenter);
    return () => {
      window.removeEventListener("resize", recenter);
      stopRef.current?.();
    };
  }, []);

  const onMouseDown = useCallback((event: MouseEvent) => {
    const card = cardRef.current;
    const target = event.target as Element | null;
    if (event.button !== 0 || card === null || target?.closest(NOT_A_HANDLE)) {
      return;
    }
    event.preventDefault();
    const base = offsetRef.current;
    const room = limits(card, base);
    const startX = event.clientX;
    const startY = event.clientY;
    const move = (e: globalThis.MouseEvent) => {
      setOffset({ x: clamp(base.x + e.clientX - startX, room.x), y: clamp(base.y + e.clientY - startY, room.y) });
    };
    const stop = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", stop);
      document.documentElement.classList.remove(DRAGGING_CLASS);
      stopRef.current = null;
    };
    stopRef.current?.();
    stopRef.current = stop;
    document.documentElement.classList.add(DRAGGING_CLASS);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", stop);
  }, []);

  const moved = offset.x !== 0 || offset.y !== 0;
  return {
    cardRef,
    cardStyle: moved ? { translate: `${offset.x}px ${offset.y}px` } : undefined,
    handleProps: { "data-drag-handle": "", onMouseDown },
  };
}
