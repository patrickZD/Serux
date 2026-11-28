import { describe, expect, it, vi } from "vitest";

import { anchorBelow, endOfLine, inlineRows, INLINE_ROWS, START_ROWS, type AnchorHost } from "./inlineAnchor";

function host(over: { baseY?: number; cursorY?: number; rows?: number; viewportY?: number; refuse?: number[] | "all" } = {}) {
  const offsets: number[] = [];
  const decorations: Array<{ x?: number; width?: number; height?: number; layer?: string }> = [];
  const disposed = { marker: 0, decoration: 0 };
  let render: ((el: HTMLElement) => void) | null = null;
  const term: AnchorHost = {
    rows: over.rows ?? 24,
    cols: 80,
    buffer: { active: { baseY: over.baseY ?? 0, cursorY: over.cursorY ?? 0, viewportY: over.viewportY ?? 0 } },
    registerMarker: ((offset = 0) => {
      offsets.push(offset);
      if (over.refuse === "all" || over.refuse?.includes(offset)) {
        return undefined;
      }
      return { dispose: () => (disposed.marker += 1), onDispose: () => ({ dispose: () => undefined }) } as never;
    }) as unknown as AnchorHost["registerMarker"],
    registerDecoration: (options) => {
      decorations.push(options);
      return {
        onRender: (fn: (el: HTMLElement) => void) => {
          render = fn;
          return { dispose: () => undefined };
        },
        dispose: () => (disposed.decoration += 1),
      } as never;
    },
  };
  return { term, offsets, decorations, disposed, paint: (el: HTMLElement) => render?.(el) };
}

describe("inlineRows", () => {
  it("is at most the most rows, and leaves eight rows of the terminal in view, never under 3", () => {
    expect(inlineRows(60)).toBe(INLINE_ROWS);
    expect(inlineRows(36)).toBe(INLINE_ROWS);
    expect(inlineRows(34)).toBe(26);
    expect(inlineRows(24)).toBe(16);
    expect(inlineRows(8)).toBe(3);
    expect(inlineRows(3)).toBe(3);
  });
});

describe("anchorBelow", () => {
  it("puts the marker on the selected row itself, counted from the cursor line", () => {
    const h = host({ baseY: 100, cursorY: 10 });
    anchorBelow(h.term, 105, () => undefined);
    // The cursor is on line 110, so line 105 is 5 above it. The gap opens after that row.
    expect(h.offsets).toEqual([-5]);
  });

  it("moves the drawn element down one row, onto the gap under the marker's row", () => {
    const h = host();
    anchorBelow(h.term, 2, () => undefined);
    const el = document.createElement("div");
    el.style.height = `${START_ROWS * 20}px`;
    h.paint(el);
    expect(el.style.transform).toBe("translateY(20px)");
  });

  it("covers the full width from column 0 in the top layer, at the start height", () => {
    const h = host({ baseY: 0, cursorY: 5 });
    anchorBelow(h.term, 2, () => undefined);
    expect(h.decorations[0]).toMatchObject({ x: 0, width: 80, layer: "top", height: START_ROWS });
  });

  // The box starts small and grows with the reply, so no block of empty rows is reserved
  // before there is anything to show (maintainer 2026-11-28).
  it("starts at the same height wherever the selected row is", () => {
    const near = host({ baseY: 0, cursorY: 5, viewportY: 0 });
    anchorBelow(near.term, 22, () => undefined);
    expect(near.decorations[0]?.height).toBe(START_ROWS);
  });

  it("starts with fewer rows on a terminal too small for them", () => {
    const small = host({ rows: 8 });
    const anchor = anchorBelow(small.term, 2, () => undefined);
    expect(anchor?.rows).toBe(inlineRows(8));
  });

  it("hands over the element each time it is drawn", () => {
    const h = host();
    const seen: HTMLElement[] = [];
    anchorBelow(h.term, 2, (el) => seen.push(el));
    const el = document.createElement("div");
    h.paint(el);
    expect(seen).toEqual([el]);
    expect(el.classList.contains("srx-inline-host")).toBe(true);
  });

  it("stops mouse and key events at the element so the terminal does not see them", () => {
    const h = host();
    anchorBelow(h.term, 2, () => undefined);
    const el = document.createElement("div");
    h.paint(el);
    const outer = vi.fn();
    const parent = document.createElement("div");
    parent.append(el);
    for (const type of ["mousedown", "mouseup", "keydown", "keyup", "keypress", "wheel"]) {
      parent.addEventListener(type, outer);
      el.dispatchEvent(new Event(type, { bubbles: true }));
    }
    expect(outer).not.toHaveBeenCalled();
  });

  it("returns null when no marker can be made, as on the alternate screen", () => {
    const h = host({ refuse: "all" });
    expect(anchorBelow(h.term, 2, () => undefined)).toBeNull();
  });

  it("disposes the decoration and the marker", () => {
    const h = host();
    const anchor = anchorBelow(h.term, 2, () => undefined);
    anchor?.dispose();
    expect(h.disposed).toEqual({ marker: 1, decoration: 1 });
  });
});

describe("the row the gap opens after", () => {
  // A long line wraps over several screen rows. The box must come after the last of them,
  // not between two of them (maintainer 2026-11-28).
  const wrapped = (flags: boolean[]) => ({
    getLine: (y: number) => (y >= 0 && y < flags.length ? { isWrapped: flags[y] === true } : undefined),
  });

  it("is the row itself for a line that does not wrap", () => {
    expect(endOfLine(wrapped([false, false, false]), 1)).toBe(1);
  });

  it("is the last row of a line that wraps over three rows, wherever in it the selection is", () => {
    const buffer = wrapped([false, false, true, true, false]);
    expect(endOfLine(buffer, 1)).toBe(3);
    expect(endOfLine(buffer, 2)).toBe(3);
  });

  it("stops at the end of the buffer", () => {
    expect(endOfLine(wrapped([false, true, true]), 0)).toBe(2);
  });

  it("is the row itself when the terminal cannot say", () => {
    expect(endOfLine({}, 4)).toBe(4);
  });
});
