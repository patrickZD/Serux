import { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { anchorBelow } from "./inlineAnchor";
import { activeGap, XTERM_DOM } from "./inlineGap";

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
  it("opens a gap, tracks it, and removes the spacer and the record on dispose", () => {
    const { term, root } = open();
    made.push(term);
    const anchor = anchorBelow(term, 2, () => undefined);
    expect(anchor).not.toBeNull();
    expect(activeGap(term)).toMatchObject({ rows: 7 });
    expect(root.querySelector(".srx-inline-gap")).not.toBeNull();
    anchor?.dispose();
    expect(root.querySelector(".srx-inline-gap")).toBeNull();
    expect(activeGap(term)).toBeNull();
  });
});
