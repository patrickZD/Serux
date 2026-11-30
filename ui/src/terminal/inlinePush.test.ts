import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { anchorBelow } from "./inlineAnchor";
import { activeGap, blankBelow, pushFor } from "./inlineGap";

const made: Terminal[] = [];
beforeEach(() => {
  // jsdom has no matchMedia, which xterm reads for the device pixel ratio.
  window.matchMedia ??= ((query: string) =>
    ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => {
  vi.restoreAllMocks();
  made.splice(0).forEach((t) => t.dispose());
  document.body.innerHTML = "";
});

// DESIGN.md 3.6, maintainer 2026-11-30: at the newest rows the last row with text is
// never pushed off the screen and the selected row never slides off the top.
describe("pushFor", () => {
  const rowH = 20;
  const at = (boxRows: number, index: number, free: number, live = true) =>
    pushFor({ boxRows, rowH, index, free, live });

  it("pushes the whole box and slides by it with rows above to take it", () => {
    expect(at(12, 20, 0)).toEqual({ pushRows: 12, slide: 240 });
  });
  it("lets the empty rows at the bottom take the push first", () => {
    expect(at(12, 5, 200)).toEqual({ pushRows: 12, slide: 40 });
  });
  it("near the top pushes what the rows above can take; the box covers the rest", () => {
    expect(at(12, 5, 0)).toEqual({ pushRows: 4, slide: 80 });
    expect(at(12, 1, 0)).toEqual({ pushRows: 0, slide: 0 });
  });
  it("pushes the whole box and slides nothing when scrolled up", () => {
    expect(at(12, 5, 0, false)).toEqual({ pushRows: 12, slide: 0 });
  });
  it("never pushes the last row with text off, never slides the selected row off", () => {
    for (let index = 0; index <= 40; index++) {
      for (const free of [0, 7, 20, 95, 300]) {
        for (const boxRows of [3, 12, 28]) {
          const p = at(boxRows, index, free);
          expect(p.pushRows * rowH - p.slide).toBeLessThanOrEqual(free);
          expect(p.slide).toBeLessThanOrEqual(Math.max(0, (index - 1) * rowH));
          expect(p.pushRows).toBeLessThanOrEqual(boxRows);
        }
      }
    }
  });
});

function term10(): Terminal {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const term = new Terminal({ cols: 40, rows: 10, allowProposedApi: true });
  term.open(host);
  made.push(term);
  return term;
}
const put = (term: Terminal, text: string) => new Promise<void>((done) => term.write(text, done));

describe("blankBelow", () => {
  it("counts the empty rows under the cursor at the bottom", async () => {
    const term = term10();
    await put(term, "a\r\nb");
    expect(blankBelow(term)).toBe(8);
  });
  it("stops at a row with text below the cursor", async () => {
    const term = term10();
    await put(term, "a\r\nb\x1b[9;1Hz\x1b[2;2H");
    expect(blankBelow(term)).toBe(1);
  });
});

// jsdom has no layout: the terminal is 40 rows, 800 px, each row 20 px.
function fullScreen(): { term: Terminal; host: HTMLElement } {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const term = new Terminal({ cols: 40, rows: 40, allowProposedApi: true });
  term.open(host);
  made.push(term);
  const original = HTMLElement.prototype.getBoundingClientRect;
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect");
  spy.mockImplementation(function (this: HTMLElement) {
    const rect = original.call(this);
    if (this === term.element) {
      return { ...rect, height: 800 } as DOMRect;
    }
    const inRows = this.parentElement?.classList.contains("xterm-rows") === true;
    const isRow = inRows && !this.classList.contains("srx-inline-gap");
    return isRow ? ({ ...rect, height: 20 } as DOMRect) : rect;
  });
  return { term, host };
}

describe("the gap on a full screen", () => {
  const gapPx = (host: HTMLElement) => host.querySelector<HTMLElement>(".srx-inline-gap")?.style.height;
  const fill = "x\r\n".repeat(39) + "x";

  it("keeps the last row on screen with the selected row near the top", async () => {
    const { term, host } = fullScreen();
    await put(term, fill);
    const anchor = anchorBelow(term, 5, () => undefined);
    // Five rows above the selected one can slide off: the gap pushes five rows, the box keeps
    // its twelve and covers the other seven.
    expect(gapPx(host)).toBe("100px");
    expect(anchor?.slidePx).toBe(100);
    expect(anchor?.rows).toBe(12);
    // The time column opens as many rows as the terminal pushes.
    expect(activeGap(term)?.rows).toBe(5);
    anchor?.dispose();
  });

  it("works it out again when output moves the selected row up", async () => {
    const { term, host } = fullScreen();
    await put(term, fill);
    const anchor = anchorBelow(term, 5, () => undefined);
    await put(term, "\r\ny\r\ny\r\ny");
    term.refresh(0, term.rows - 1);
    // Three rows scrolled out: two rows are left above the selected one.
    expect(gapPx(host)).toBe("40px");
    expect(anchor?.slidePx).toBe(40);
    anchor?.dispose();
  });
});
