import { describe, expect, it, vi } from "vitest";

import { anchorBelow, inlineRows, MAX_INLINE_ROWS, type AnchorHost } from "./inlineAnchor";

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
  it("is at most 10 rows and at least 3, fewer when the selection is near the bottom", () => {
    expect(inlineRows(24, 2)).toBe(MAX_INLINE_ROWS);
    expect(inlineRows(24, 20)).toBe(3);
    expect(inlineRows(24, 15)).toBe(MAX_INLINE_ROWS);
    expect(inlineRows(24, 19)).toBe(4);
    expect(inlineRows(3, 0)).toBe(3);
  });
});

describe("anchorBelow", () => {
  it("puts the marker on the row under the selected one, counted from the cursor line", () => {
    const h = host({ baseY: 100, cursorY: 10 });
    anchorBelow(h.term, 105, () => undefined);
    // Buffer line 106 is the row under line 105; the cursor is on line 110.
    expect(h.offsets).toEqual([-4]);
  });

  it("covers the full width from column 0 in the top layer, at most 10 rows high", () => {
    const h = host({ baseY: 0, cursorY: 5 });
    anchorBelow(h.term, 2, () => undefined);
    expect(h.decorations[0]).toMatchObject({ x: 0, width: 80, layer: "top", height: MAX_INLINE_ROWS });
  });

  it("limits the height to the rows left under the selection", () => {
    const h = host({ baseY: 0, cursorY: 5, viewportY: 0 });
    anchorBelow(h.term, 15, () => undefined);
    expect(h.decorations[0]?.height).toBe(inlineRows(24, 15));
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

  it("falls back to the selected row itself when there is no row under it", () => {
    const h = host({ baseY: 0, cursorY: 3, refuse: [0] });
    expect(anchorBelow(h.term, 2, () => undefined)).not.toBeNull();
    expect(h.offsets).toEqual([0, -1]);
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
