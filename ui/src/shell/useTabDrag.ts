import { useRef, useState, type PointerEvent } from "react";

/** Pixels the pointer must travel before a press on a tab becomes a drag. */
const DRAG_START_PX = 4;

interface Press {
  id: string;
  startX: number;
  dragging: boolean;
}

/**
 * Dragging a tab sideways to a new place (DESIGN.md 3.1.19). Pointer events,
 * not HTML drag and drop: the Windows WebView takes HTML drag events for its own
 * file drop. The tab is dropped where the pointer lets go; while it is held, the
 * tab it will land before is marked. A press that hardly moved stays a click.
 */
export function useTabDrag(
  order: readonly string[],
  boxes: () => Map<string, DOMRect>,
  onMove: ((connectionId: string, toIndex: number) => void) | undefined,
) {
  const press = useRef<Press | null>(null);
  const swallowClick = useRef(false);
  const [drop, setDrop] = useState<{ id: string; at: number } | null>(null);

  /** How many of the other tabs have their middle left of `x`. */
  const placeFor = (id: string, x: number): number => {
    const all = boxes();
    return order.filter((o) => o !== id && (all.get(o)?.left ?? 0) + (all.get(o)?.width ?? 0) / 2 < x).length;
  };

  const down = (id: string, e: PointerEvent<HTMLElement>) => {
    if (onMove === undefined || e.button !== 0) {
      return;
    }
    press.current = { id, startX: e.clientX, dragging: false };
    e.currentTarget.setPointerCapture?.(e.pointerId);
  };

  const move = (e: PointerEvent<HTMLElement>) => {
    const p = press.current;
    if (p === null) {
      return;
    }
    if (!p.dragging && Math.abs(e.clientX - p.startX) < DRAG_START_PX) {
      return;
    }
    p.dragging = true;
    setDrop({ id: p.id, at: placeFor(p.id, e.clientX) });
  };

  const up = (e: PointerEvent<HTMLElement>) => {
    const p = press.current;
    press.current = null;
    setDrop(null);
    if (p === null || !p.dragging || onMove === undefined) {
      return;
    }
    swallowClick.current = true;
    const at = placeFor(p.id, e.clientX);
    if (at !== order.indexOf(p.id)) {
      onMove(p.id, at);
    }
  };

  /** True once for the click that ends a drag, so the drop does not also select. */
  const takeClick = (): boolean => {
    const was = swallowClick.current;
    swallowClick.current = false;
    return was;
  };

  return { drop, down, move, up, takeClick };
}
