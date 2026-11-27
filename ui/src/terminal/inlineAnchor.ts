import type { IDisposable, Terminal } from "@xterm/xterm";

// The one place that uses xterm's proposed decoration API for the inline chat
// (plan 5.5, spec Q16). A marker pins the box to the row under the selected one;
// the decoration draws over the rows below it without pushing them down, hides
// itself when the row scrolls off and keeps its content when it comes back. If a
// later xterm changes the API, this is the only file to look at.

/** The box is at most this many terminal rows tall (spec Q16). */
export const MAX_INLINE_ROWS = 10;
const MIN_INLINE_ROWS = 3;

/** The part of xterm the anchor needs; a test can stand in for it. */
export type AnchorHost = Pick<Terminal, "registerMarker" | "registerDecoration" | "rows" | "cols"> & {
  buffer: { active: Pick<Terminal["buffer"]["active"], "baseY" | "cursorY" | "viewportY"> };
};

export interface InlineAnchor extends IDisposable {
  /** True when the box went away by itself: its row left the scrollback. */
  readonly lost: boolean;
}

/** Rows the box takes: the room under the selected row, within 3 and 10. */
export function inlineRows(totalRows: number, rowInViewport: number): number {
  const below = totalRows - rowInViewport - 1;
  return Math.min(MAX_INLINE_ROWS, Math.max(MIN_INLINE_ROWS, below));
}

/**
 * Pins a box under buffer line `line`. `onElement` gets the element the box is
 * drawn into, now and each time xterm draws it again. The element swallows mouse
 * and key events, so selecting or typing in the box never reaches the terminal.
 * Returns `null` when there is nowhere to pin it (the alternate screen).
 */
export function anchorBelow(
  term: AnchorHost,
  line: number,
  onElement: (el: HTMLElement) => void,
  onLost?: () => void,
): InlineAnchor | null {
  const { baseY, cursorY, viewportY } = term.buffer.active;
  const cursorLine = baseY + cursorY;
  // The row under the selection; on the last row of the buffer there is none, so the
  // box starts at the selected row itself.
  const marker = term.registerMarker(line + 1 - cursorLine) ?? term.registerMarker(line - cursorLine);
  if (marker === undefined) {
    return null;
  }
  const decoration = term.registerDecoration({
    marker,
    x: 0,
    width: term.cols,
    height: inlineRows(term.rows, line - viewportY),
    layer: "top",
  });
  if (decoration === undefined) {
    marker.dispose();
    return null;
  }
  const state = { lost: false };
  const rendered = decoration.onRender((el) => {
    seal(el);
    onElement(el);
  });
  const gone = marker.onDispose(() => {
    state.lost = true;
    onLost?.();
  });
  return {
    get lost() {
      return state.lost;
    },
    dispose: () => {
      gone.dispose();
      rendered.dispose();
      decoration.dispose();
      marker.dispose();
    },
  };
}

const SEALED = ["mousedown", "mouseup", "click", "dblclick", "wheel", "keydown", "keyup", "keypress", "contextmenu"];

/** Marks the element once and cuts the events that would reach the terminal under it. */
function seal(el: HTMLElement): void {
  if (el.classList.contains("srx-inline-host")) {
    return;
  }
  el.classList.add("srx-inline-host");
  for (const type of SEALED) {
    el.addEventListener(type, (event) => event.stopPropagation());
  }
}
