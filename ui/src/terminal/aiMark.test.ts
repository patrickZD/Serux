import { readFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, describe, expect, it, vi } from "vitest";

import { AI_MARK_OSC, registerAiMark, type AiMarkHost } from "./aiMark";

afterEach(() => {
  document.body.innerHTML = "";
});

/**
 * What xterm gives the mark: an OSC handler registry, markers that know their line, and decorations.
 * `lineNow` is the line the cursor is on; every marker made takes it.
 */
function host(cols = 80) {
  const oscHandlers = new Map<number, (data: string) => boolean | Promise<boolean>>();
  const decorations: Array<{
    options: {
      x?: number;
      width?: number;
      height?: number;
      marker: { line: number };
      overviewRulerOptions?: { color: string; position?: string };
    };
    el: HTMLElement;
  }> = [];
  const disposed: number[] = [];
  const state = { lineNow: 10 };
  const term: AiMarkHost = {
    cols,
    parser: {
      registerOscHandler: (id, handler) => {
        oscHandlers.set(id, handler);
        return { dispose: () => disposed.push(id) };
      },
    },
    registerMarker: vi.fn(() => ({ line: state.lineNow, dispose: () => undefined }) as never),
    registerDecoration: vi.fn((options) => {
      const el = document.createElement("div");
      document.body.append(el);
      decorations.push({ options, el });
      return {
        onRender: (cb: (el: HTMLElement) => void) => {
          cb(el);
          return { dispose: () => undefined };
        },
        dispose: () => undefined,
      } as never;
    }),
  };
  const send = (data: string) => oscHandlers.get(AI_MARK_OSC)?.(data);
  return { term, oscHandlers, decorations, disposed, state, send };
}

describe("aiMark wash (AC-181)", () => {
  it("handles the private OSC number of the fold and says it handled it", () => {
    const h = host();
    registerAiMark(h.term);

    expect(h.oscHandlers.get(AI_MARK_OSC)).toBeDefined();
    expect(h.send("ai-begin")).toBe(true);
  });

  it("washes one row when the command did not wrap", () => {
    const h = host(100);
    registerAiMark(h.term);

    h.state.lineNow = 10;
    h.send("ai-begin");
    h.send("ai-end");

    expect(h.decorations).toHaveLength(1);
    expect(h.decorations[0]?.options).toMatchObject({ x: 0, width: 100, height: 1 });
    expect(h.decorations[0]?.options.marker.line).toBe(10);
  });

  it("washes every row a long command wrapped onto", () => {
    const h = host();
    registerAiMark(h.term);

    h.state.lineNow = 10;
    h.send("ai-begin");
    h.state.lineNow = 12;
    h.send("ai-end");

    expect(h.decorations).toHaveLength(1);
    expect(h.decorations[0]?.options).toMatchObject({ x: 0, height: 3 });
    expect(h.decorations[0]?.options.marker.line).toBe(10);
  });

  it("draws nothing for an end mark with no begin mark, or for a text it does not know", () => {
    const h = host();
    registerAiMark(h.term);

    h.send("ai-end");
    h.send("<img src=x onerror=alert(1)>");
    h.send("ai");

    expect(h.decorations).toHaveLength(0);
    expect(document.body.querySelector("img")).toBeNull();
  });

  it("answers a begin mark that is never closed with nothing, and starts over on the next one", () => {
    const h = host();
    registerAiMark(h.term);

    h.state.lineNow = 3;
    h.send("ai-begin");
    h.state.lineNow = 20;
    h.send("ai-begin");
    h.state.lineNow = 21;
    h.send("ai-end");

    expect(h.decorations).toHaveLength(1);
    expect(h.decorations[0]?.options.marker.line).toBe(20);
    expect(h.decorations[0]?.options).toMatchObject({ height: 2 });
  });

  it("puts no text in the wash: the words are in the line itself", () => {
    const h = host();
    registerAiMark(h.term);
    h.send("ai-begin");
    h.send("ai-end");

    expect(h.decorations[0]?.el.textContent).toBe("");
    expect(h.decorations[0]?.el.className).toContain("srx-aiwash");
  });

  it("does nothing, and does not throw, where decorations are not available", () => {
    const h = host();
    h.term.registerDecoration = vi.fn(() => {
      throw new Error("proposed API");
    });
    registerAiMark(h.term);

    h.send("ai-begin");
    expect(() => h.send("ai-end")).not.toThrow();
  });

  it("does nothing, and does not throw, for a terminal that has no parser", () => {
    const h = host();
    const bare: AiMarkHost = { cols: 80, registerMarker: h.term.registerMarker, registerDecoration: h.term.registerDecoration };

    const mark = registerAiMark(bare);

    expect(() => mark.dispose()).not.toThrow();
    expect(h.oscHandlers.size).toBe(0);
  });

  // Maintainer 2026-12-13: a short cyan tick on the scrollbar track where an AI command is.
  it("puts a tick on the scrollbar track in the color it is given", () => {
    const h = host();
    registerAiMark(h.term, { rulerColor: () => "#5ccfd6" });
    h.send("ai-begin");
    h.send("ai-end");

    expect(h.decorations[0]?.options.overviewRulerOptions).toEqual({ color: "#5ccfd6", position: "full" });
  });

  it("puts no tick when no color is given or the theme has none", () => {
    const h = host();
    registerAiMark(h.term);
    h.send("ai-begin");
    h.send("ai-end");
    registerAiMark(h.term, { rulerColor: () => "" });
    h.send("ai-begin");
    h.send("ai-end");

    expect(h.decorations[0]?.options.overviewRulerOptions).toBeUndefined();
    expect(h.decorations[1]?.options.overviewRulerOptions).toBeUndefined();
  });

  it("can be taken away", () => {
    const h = host();
    const mark = registerAiMark(h.term);
    mark.dispose();
    expect(h.disposed).toEqual([AI_MARK_OSC]);
  });
});

describe("AI wash style (terminal.css)", () => {
  const rule = () => {
    const css = readFileSync(join(__dirname, "terminal.css"), "utf8");
    return /\.srx-aiwash\s*\{[^}]*\}/.exec(css)?.[0] ?? "";
  };

  it("is a faint tint of the accent from the theme, not a fixed color", () => {
    expect(rule()).toMatch(/background:\s*color-mix\(in srgb,\s*var\(--srx-accent-primary\)\s*\d+%,\s*transparent\)/);
    expect(rule()).not.toMatch(/#[0-9a-f]{3,8}/i);
  });

  it("lets the mouse through, so selecting text on those rows still works", () => {
    expect(rule()).toMatch(/pointer-events:\s*none/);
  });
});
