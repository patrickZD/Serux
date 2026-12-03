import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { anchorBelow } from "./inlineAnchor";
import { activeGap, fitRows, peekAfter, shouldSlide, thumbFor, XTERM_DOM } from "./inlineGap";

// The inline chat's push-down reaches into xterm's DOM renderer (inlineGap.ts). These
// tests open a REAL terminal and check every internal that file relies on, so an xterm
// upgrade that renames or restructures one fails here, loudly, and not as a layout bug
// that only shows in a browser. jsdom has no layout, so sizes are not checked here.

function open(): { term: Terminal; root: HTMLElement } {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const term = new Terminal({ cols: 40, rows: 10, allowProposedApi: true });
  term.open(host);
  return { term, root: host };
}

const made: Terminal[] = [];
beforeEach(() => {
  // jsdom has no matchMedia, which xterm reads for the device pixel ratio.
  window.matchMedia ??= ((query: string) =>
    ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => {
  made.splice(0).forEach((t) => t.dispose());
  document.body.innerHTML = "";
});

describe("xterm DOM the inline gap relies on", () => {
  it("has the screen element the rows are slid on", () => {
    const { term, root } = open();
    made.push(term);
    expect(root.querySelector(XTERM_DOM.screen), `missing ${XTERM_DOM.screen}`).not.toBeNull();
  });

  it("has one div per row in the rows container, in order", () => {
    const { term, root } = open();
    made.push(term);
    const rows = root.querySelector(XTERM_DOM.rows);
    expect(rows, `missing ${XTERM_DOM.rows}`).not.toBeNull();
    expect(Array.from(rows?.children ?? []).every((c) => c.tagName === "DIV")).toBe(true);
    expect(rows?.children.length).toBe(10);
  });

  it("draws a selection as divs with an inline top and height in the selection container", async () => {
    const { term, root } = open();
    made.push(term);
    await new Promise<void>((done) => term.write("hello\r\nworld", done));
    term.select(0, 0, 8);
    const divs = () => Array.from(root.querySelector(XTERM_DOM.selection)?.children ?? []) as HTMLElement[];
    // The renderer draws on the next animation frame.
    await vi.waitFor(() => expect(divs().length, `no divs in ${XTERM_DOM.selection}`).toBeGreaterThan(0));
    for (const div of divs()) {
      expect(div.style.top, "selection div top").toMatch(/px$/);
      expect(div.style.height, "selection div height").toMatch(/px$/);
    }
  });

  it("places a decoration in the decoration container with an inline top", () => {
    const { term, root } = open();
    made.push(term);
    const marker = term.registerMarker(0);
    const decoration = marker === undefined ? undefined : term.registerDecoration({ marker, height: 2 });
    let top = "";
    decoration?.onRender((el) => (top = el.style.top));
    // Rendering is asynchronous in the real app; ask the renderer for it.
    term.refresh(0, term.rows - 1);
    expect(root.querySelector(XTERM_DOM.decorations), `missing ${XTERM_DOM.decorations}`).not.toBeNull();
    expect(decoration, "registerDecoration returned nothing").toBeDefined();
    expect(top === "" || top.endsWith("px")).toBe(true);
  });
});

describe("anchorBelow on a real terminal", () => {
  // A tab that is not shown is 0 by 0, so every row reads 0 px tall. The gap must keep its height
  // then, and work itself out again when the tab is shown: xterm draws only when its content
  // changes, so without this the gap came back collapsed after a tab switch and the rows were not
  // pushed down until the person clicked in the box (maintainer 2026-11-29).
  describe("when the tab is hidden and shown again", () => {
    const rowHeight = { value: 20 };
    const sizeObservers: Array<() => void> = [];
    beforeEach(() => {
      rowHeight.value = 20;
      sizeObservers.length = 0;
      vi.stubGlobal(
        "ResizeObserver",
        class {
          constructor(cb: () => void) {
            sizeObservers.push(cb);
          }
          observe() {}
          disconnect() {}
          unobserve() {}
        },
      );
      const original = HTMLElement.prototype.getBoundingClientRect;
      vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
        const rect = original.call(this);
        const isRow = this.parentElement?.classList.contains("xterm-rows") === true && !this.classList.contains("srx-inline-gap");
        return isRow ? ({ ...rect, height: rowHeight.value } as DOMRect) : rect;
      });
    });
    afterEach(() => {
      vi.restoreAllMocks();
      vi.unstubAllGlobals();
    });

    it("keeps the gap height while every row reads 0 px", () => {
      const { term, root } = open();
      made.push(term);
      const anchor = anchorBelow(term, 2, () => undefined);
      const spacer = root.querySelector<HTMLElement>(".srx-inline-gap");
      expect(spacer?.style.height).toBe("60px");

      rowHeight.value = 0;
      term.refresh(0, term.rows - 1);

      expect(spacer?.style.height).toBe("60px");
      anchor?.dispose();
    });

    it("works the gap out again when the box gets its size back, with no render in between", () => {
      const { term, root } = open();
      made.push(term);
      const anchor = anchorBelow(term, 2, () => undefined);
      const spacer = root.querySelector<HTMLElement>(".srx-inline-gap");
      // The state a tab switch leaves: the spacer was written while hidden.
      (spacer as HTMLElement).style.height = "0px";
      Object.defineProperty(term.element, "clientWidth", { configurable: true, value: 400 });

      sizeObservers.forEach((cb) => cb());

      expect(spacer?.style.height).toBe("60px");
      anchor?.dispose();
    });
  });

  it("opens a gap, tracks it, and removes the spacer and the record on dispose", () => {
    const { term, root } = open();
    made.push(term);
    const anchor = anchorBelow(term, 2, () => undefined);
    expect(anchor).not.toBeNull();
    expect(activeGap(term)).toMatchObject({ rows: 3 });
    expect(root.querySelector(".srx-inline-gap")).not.toBeNull();
    anchor?.dispose();
    expect(root.querySelector(".srx-inline-gap")).toBeNull();
    expect(activeGap(term)).toBeNull();
  });
});

describe("when the rows slide up", () => {
  // Sliding hides the rows at the top so the newest rows stay in view. That is only
  // right while the view shows the newest rows. Scrolled up, the rows at the bottom
  // are old ones, and sliding would make the first lines of the scrollback
  // unreachable (maintainer 2026-11-28).
  it("slides while the view is at the newest rows", () => {
    expect(shouldSlide({ viewportY: 120, baseY: 120 })).toBe(true);
  });

  it("slides when there is no scrollback at all", () => {
    expect(shouldSlide({ viewportY: 0, baseY: 0 })).toBe(true);
  });

  it("does not slide once the view is scrolled up, so the first line of the scrollback can be reached", () => {
    expect(shouldSlide({ viewportY: 119, baseY: 120 })).toBe(false);
    expect(shouldSlide({ viewportY: 0, baseY: 120 })).toBe(false);
  });
});

// The gap is as tall as the box needs, no more (maintainer 2026-11-28: a block of empty rows
// reserved before the reply came looked bad, and a tall gap hid the newest rows).
describe("how many rows the gap takes", () => {
  const base = { min: 11, max: 18, spare: 0, rowH: 20, index: 30, live: true };

  it("starts at the least rows and grows with what the box wants, up to the most", () => {
    expect(fitRows({ ...base, wanted: 11 })).toBe(11);
    expect(fitRows({ ...base, wanted: 14 })).toBe(14);
    expect(fitRows({ ...base, wanted: 40 })).toBe(18);
  });

  it("never takes more than the rows above the selection can slide away", () => {
    // 13 rows above the selected row, and 20px spare: 13 x 20 + 20 = 280px = 14 rows to give.
    expect(fitRows({ ...base, wanted: 18, index: 14, spare: 20 })).toBe(14);
  });

  it("keeps the least rows when the selection is near the top and nothing can slide away", () => {
    expect(fitRows({ ...base, wanted: 18, index: 2 })).toBe(11);
  });

  it("does not shrink for the slide when the view is scrolled up, where the rows below are old", () => {
    expect(fitRows({ ...base, wanted: 18, index: 2, live: false })).toBe(18);
  });

  it("works without layout, where the row height is zero", () => {
    expect(fitRows({ ...base, wanted: 14, rowH: 0 })).toBe(14);
  });
});

describe("peekAfter", () => {
  // DESIGN.md 3.1.10: the wheel brings back the rows the box slid off the top.
  it("scrolling up shows more of the slid rows, down shows fewer", () => {
    expect(peekAfter(0, 100, -30)).toBe(30);
    expect(peekAfter(30, 100, -30)).toBe(60);
    expect(peekAfter(60, 100, 40)).toBe(20);
  });

  it("stays between nothing and the whole slide", () => {
    expect(peekAfter(90, 100, -50)).toBe(100);
    expect(peekAfter(10, 100, 50)).toBe(0);
  });

  it("is nothing when nothing slid", () => {
    expect(peekAfter(0, 0, -30)).toBe(0);
    expect(peekAfter(20, 0, 0)).toBe(0);
  });
});

describe("the wheel while the box slid rows off the top", () => {
  // DESIGN.md 3.1.10 (maintainer 2026-12-03): with no scrollback the slid rows come back by wheel.
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} unobserve() {} });
    const original = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const rect = original.call(this);
      const isRow = this.parentElement?.classList.contains("xterm-rows") === true && !this.classList.contains("srx-inline-gap");
      if (isRow) {
        return { ...rect, height: 20 } as DOMRect;
      }
      // The terminal's box is exactly its rows tall: nothing spare at the bottom.
      return this.classList.contains("terminal") ? ({ ...rect, height: 200 } as DOMRect) : rect;
    });
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  async function slid() {
    const { term, root } = open();
    made.push(term);
    // A full screen with the prompt on the last row and no scrollback.
    await new Promise<void>((done) => term.write(Array.from({ length: 10 }, (_, i) => `row ${i}`).join("\r\n"), done));
    const anchor = anchorBelow(term, 6, () => undefined);
    const screen = root.querySelector<HTMLElement>(XTERM_DOM.screen) as HTMLElement;
    return { term, root, screen, anchor };
  }

  const wheel = (root: HTMLElement, deltaY: number) => {
    const event = new WheelEvent("wheel", { deltaY, bubbles: true, cancelable: true });
    root.querySelector(XTERM_DOM.screen)?.dispatchEvent(event);
    return event;
  };

  it("brings the rows back one wheel step at a time and keeps the step from the program", async () => {
    const { root, screen, anchor } = await slid();
    const moved = Number(/translateY\((-?\d+)px\)/.exec(screen.style.transform)?.[1] ?? 0);
    expect(moved, "the box should have slid the rows up").toBeLessThan(0);

    const up = wheel(root, -20);
    expect(up.defaultPrevented).toBe(true);
    const after = Number(/translateY\((-?\d+)px\)/.exec(screen.style.transform)?.[1] ?? 0);
    expect(after).toBe(moved + 20);
    anchor?.dispose();
  });

  it("lets the wheel through once every row is back, and when nothing slid", async () => {
    const { root, anchor } = await slid();
    wheel(root, -10_000);
    expect(wheel(root, -20).defaultPrevented, "all rows are back: the wheel goes on").toBe(false);
    anchor?.dispose();
    expect(wheel(root, -20).defaultPrevented, "no box, nothing slid").toBe(false);
  });
});

describe("thumbFor", () => {
  it("has no thumb when nothing slid", () => {
    expect(thumbFor(200, 0, 0)).toBeNull();
    expect(thumbFor(0, 40, 0)).toBeNull();
  });

  it("sits at the bottom with the newest rows and at the top with all rows back", () => {
    const bottom = thumbFor(200, 100, 0);
    const top = thumbFor(200, 100, 100);
    expect(bottom && bottom.top + bottom.height).toBeCloseTo(200);
    expect(top?.top).toBe(0);
  });

  it("is shorter the more is hidden, and never thinner than a grip", () => {
    expect(thumbFor(200, 100, 0)?.height ?? 0).toBeGreaterThan(thumbFor(200, 400, 0)?.height ?? 0);
    expect(thumbFor(200, 100_000, 0)?.height).toBe(24);
  });
});
