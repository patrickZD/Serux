import type { Terminal } from "@xterm/xterm";
import { useCallback, useRef, useState } from "react";

import { placeBar, type BarSide } from "./SelectionBar";
import { activeGap } from "./inlineGap";

/** What the bar needs to know about a selection. Short-lived: cleared when the selection goes. */
export interface BarSelection {
  text: string;
  /** Buffer line of the first selected row, for the receive time of the selection. */
  firstLine: number;
  /** Buffer line of the last selected row, where the inline chat goes under (AC-177). */
  lastLine: number;
  left: number;
  top: number;
  side: BarSide;
}

/** Where the selection is on screen, from xterm's own boxes. `null` when it cannot be measured. */
function measure(term: Terminal, panel: HTMLElement | null): BarSelection | null {
  const pos = term.getSelectionPosition();
  const text = term.getSelection();
  if (pos === undefined || text.trim() === "") {
    return null;
  }
  const screen = term.element?.querySelector<HTMLElement>(".xterm-screen") ?? null;
  const box = panel?.getBoundingClientRect();
  const rect = screen?.getBoundingClientRect();
  const top = viewportY(term);
  const rows = Math.max(0, term.rows - 1);
  // Rows under the inline chat's gap are drawn that many rows lower.
  const gap = activeGap(term);
  const clampRow = (y: number) => Math.min(Math.max(y - top, 0), rows) + (gap !== null && y >= gap.line ? gap.rows : 0);
  const cellW = rect !== undefined && term.cols > 0 ? rect.width / term.cols : 0;
  const cellH = rect !== undefined && term.rows > 0 ? rect.height / term.rows : 0;
  const placed = placeBar({
    startRow: clampRow(pos.start.y),
    startCol: pos.start.x,
    endRow: clampRow(pos.end.y),
    endCol: pos.end.x,
    cellW,
    cellH,
    originX: rect !== undefined && box !== undefined ? rect.left - box.left : 0,
    boxW: box?.width ?? 0,
    boxH: box?.height ?? 0,
  });
  const dy = rect !== undefined && box !== undefined ? rect.top - box.top : 0;
  // A selection that ends at the start of a row (a whole-line drag) does not include that row.
  const lastLine = pos.end.x === 0 && pos.end.y > pos.start.y ? pos.end.y - 1 : pos.end.y;
  return { text, firstLine: pos.start.y, lastLine, left: placed.left, top: placed.top + dy, side: placed.side };
}

function viewportY(term: Terminal): number {
  return term.buffer.active.viewportY;
}

/**
 * The state behind the bar by a selection (ADR-0034). The bar shows when a
 * selection is made (after the mouse is let go, not while it is dragged) and
 * goes when the selection is cleared, the terminal scrolls, or Esc is pressed.
 * Only the selected text and where it is are state; no key or byte is (ADR-0013).
 */
export function useSelectionBar() {
  const [selection, setSelection] = useState<BarSelection | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const shown = useRef(false);
  // A selection the panel makes itself (highlighting a quoted place) is not the person's.
  const quiet = useRef(false);

  const show = useCallback((next: BarSelection | null) => {
    shown.current = next !== null;
    setSelection(next);
    setHint(null);
  }, []);

  /** Listens to one terminal; returns what removes the listeners. */
  const bind = useCallback(
    (term: Terminal, container: HTMLElement, panel: () => HTMLElement | null) => {
      let dragging = false;
      const refresh = () => {
        if (!quiet.current && !dragging) {
          show(term.hasSelection() ? measure(term, panel()) : null);
        }
      };
      const down = () => {
        dragging = true;
        show(null);
      };
      const up = () => {
        if (dragging) {
          dragging = false;
          refresh();
        }
      };
      container.addEventListener("mousedown", down);
      document.addEventListener("mouseup", up);
      const change = term.onSelectionChange(refresh);
      const scroll = term.onScroll(() => shown.current && show(null));
      return () => {
        container.removeEventListener("mousedown", down);
        document.removeEventListener("mouseup", up);
        change.dispose();
        scroll.dispose();
      };
    },
    [show],
  );

  /** Esc closes the bar and the selection; true when it did, so the key is not also sent to the device. */
  const dismissOnEscape = useCallback(
    (term: Terminal): boolean => {
      if (!shown.current) {
        return false;
      }
      show(null);
      term.clearSelection();
      return true;
    },
    [show],
  );

  /** Runs `act` with selection events ignored, for a highlight the panel puts on itself. */
  const withoutBar = useCallback((act: () => void) => {
    quiet.current = true;
    try {
      act();
    } finally {
      quiet.current = false;
    }
  }, []);

  return { selection, hint, setHint, hide: () => show(null), bind, dismissOnEscape, withoutBar };
}
