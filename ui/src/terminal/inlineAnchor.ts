import type { IDisposable, Terminal } from "@xterm/xterm";

import { openGap, type GapHost } from "./inlineGap";

// The one place that uses xterm's proposed decoration API for the inline chat
// (plan 5.5, spec Q16). A marker pins the box to the row under the selected one;
// the decoration holds the box, hides itself when the row scrolls off and keeps its
// content when it comes back. The rows below move down to make room: that part reaches
// into xterm's DOM renderer and lives in `inlineGap.ts`. If a later xterm changes
// either, these two files are the only ones to look at.

/** The gap opened under the selected row, in terminal rows. Fixed: the box scrolls inside it. */
/*
 * Figure 5 draws the box ten lines of its own text high above the ask box (`.ia-wrap`: 10 x
 * 1.55 x 12px + 44px). The header, the chip, the ask box and the footer take about 190px of
 * it, so thirteen terminal rows left two lines for the reply (maintainer 2026-11-28: "the
 * reply box is too narrow to read"). Eighteen rows leave about eight.
 */
export const INLINE_ROWS = 18;
const MIN_INLINE_ROWS = 3;

/**
 * The last screen row of the logical line that `line` is on: the rows after it that
 * continue it. The box goes after that one, so a long line is never cut in two.
 */
export function endOfLine(buffer: { getLine?: (y: number) => { isWrapped: boolean } | undefined }, line: number): number {
  let end = line;
  while (buffer.getLine?.(end + 1)?.isWrapped === true) {
    end += 1;
  }
  return end;
}

/** The part of xterm the anchor needs; a test can stand in for it. */
export type AnchorHost = Pick<Terminal, "registerMarker" | "registerDecoration" | "rows" | "cols"> &
  GapHost & {
    buffer: { active: Pick<Terminal["buffer"]["active"], "baseY" | "cursorY" | "viewportY"> & { getLine?: (y: number) => { isWrapped: boolean } | undefined } };
  };

export interface InlineAnchor extends IDisposable {
  /** True when the box went away by itself: its row left the scrollback. */
  readonly lost: boolean;
  /** Rows of the gap. */
  readonly rows: number;
  /** Pixels the row area was slid up when the gap opened, to keep the newest rows in view. */
  readonly slidePx: number;
}

/** Rows the gap takes: 10, less on a very short terminal so a few rows are left. */
export function inlineRows(totalRows: number): number {
  return Math.min(INLINE_ROWS, Math.max(MIN_INLINE_ROWS, totalRows - MIN_INLINE_ROWS));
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
  onSlide?: (slidePx: number) => void,
): InlineAnchor | null {
  const { baseY, cursorY } = term.buffer.active;
  const cursorLine = baseY + cursorY;
  // The marker is on the selected row itself, which is always on the screen: xterm draws
  // no decoration whose row is off it, and the row under the last one is. The gap opens
  // after that row and the box is moved down one row onto it (below).
  const marker = term.registerMarker(endOfLine(term.buffer.active, line) - cursorLine);
  if (marker === undefined) {
    return null;
  }
  const rows = inlineRows(term.rows);
  const decoration = term.registerDecoration({ marker, x: 0, width: term.cols, height: rows, layer: "top" });
  if (decoration === undefined) {
    marker.dispose();
    return null;
  }
  const state = { lost: false };
  const rendered = decoration.onRender((el) => {
    // The element is `rows` rows tall, so one row is its height over `rows`.
    el.style.transform = `translateY(${parseFloat(el.style.height) / rows}px)`;
    seal(el);
    onElement(el);
  });
  const gone = marker.onDispose(() => {
    state.lost = true;
    onLost?.();
  });
  const gap = openGap(term, marker, decoration, rows, onSlide);
  return {
    get lost() {
      return state.lost;
    },
    rows,
    get slidePx() {
      return gap.slidePx;
    },
    dispose: () => {
      gone.dispose();
      gap.dispose();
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
