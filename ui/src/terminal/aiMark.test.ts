import { readFileSync } from "node:fs";
import { join } from "node:path";

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AI_MARK_OSC, AI_MARK_CELLS, registerAiMark, type AiMarkHost } from "./aiMark";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => {
  document.body.innerHTML = "";
});

/** What xterm gives the mark: an OSC handler registry, markers, and decorations. */
function host(cursorX = 0) {
  const oscHandlers = new Map<number, (data: string) => boolean | Promise<boolean>>();
  const decorations: Array<{ options: { x?: number; width?: number; height?: number }; el: HTMLElement }> = [];
  const markers: Array<{ disposed: boolean }> = [];
  const disposed: number[] = [];
  const term: AiMarkHost = {
    buffer: { active: { cursorX } },
    parser: {
      registerOscHandler: (id, handler) => {
        oscHandlers.set(id, handler);
        return { dispose: () => disposed.push(id) };
      },
    },
    registerMarker: vi.fn(() => {
      const marker = { disposed: false, dispose: () => undefined };
      markers.push(marker);
      return marker as never;
    }),
    registerDecoration: vi.fn((options) => {
      const el = document.createElement("div");
      document.body.append(el);
      const entry = { options, el };
      decorations.push(entry);
      return {
        onRender: (cb: (el: HTMLElement) => void) => {
          cb(el);
          return { dispose: () => undefined };
        },
        dispose: () => undefined,
      } as never;
    }),
  };
  return { term, oscHandlers, decorations, markers, disposed };
}

describe("aiMark (AC-181)", () => {
  it("handles the private OSC number of the fold and says it handled it", () => {
    const h = host();
    registerAiMark(h.term);

    const handler = h.oscHandlers.get(AI_MARK_OSC);
    expect(handler).toBeDefined();
    expect(handler?.("ai")).toBe(true);
  });

  it("puts a chip over the cells the fold left, on the line of the cursor", () => {
    const h = host();
    registerAiMark(h.term);

    h.oscHandlers.get(AI_MARK_OSC)?.("ai");

    expect(h.term.registerMarker).toHaveBeenCalledWith(0);
    expect(h.decorations).toHaveLength(1);
    expect(h.decorations[0]?.options).toMatchObject({ x: 0, width: AI_MARK_CELLS, height: 1 });
  });

  // Maintainer 2026-12-02: the chip sat at column 0 and covered the first cells of the
  // prompt ("user@host:~$ iw list" showed "r@host:~$"). The fold writes the blanks where
  // the cursor is, after the prompt, so the chip goes to the cursor's column.
  it("puts the chip on the cells at the cursor, after the prompt, not on the prompt", () => {
    const h = host(21);
    registerAiMark(h.term);

    h.oscHandlers.get(AI_MARK_OSC)?.("ai");

    expect(h.decorations[0]?.options).toMatchObject({ x: 21, width: AI_MARK_CELLS, height: 1 });
  });

  it("writes the chip text through the translation, not a fixed word", () => {
    const h = host();
    registerAiMark(h.term);
    h.oscHandlers.get(AI_MARK_OSC)?.("ai");

    expect(h.decorations[0]?.el.textContent).toBe("AI");
    expect(h.decorations[0]?.el.className).toContain("srx-aimark");
    expect(h.decorations[0]?.el.getAttribute("aria-label")).toBe("Run by the AI");
  });

  it("builds the chip with text content only, so nothing from the device becomes markup", () => {
    const h = host();
    registerAiMark(h.term);
    h.oscHandlers.get(AI_MARK_OSC)?.("<img src=x onerror=alert(1)>");

    expect(h.decorations).toHaveLength(0);
    expect(document.body.querySelector("img")).toBeNull();
  });

  it("ignores any other text in the sequence and handles the sequence anyway", () => {
    const h = host();
    registerAiMark(h.term);
    expect(h.oscHandlers.get(AI_MARK_OSC)?.("something else")).toBe(true);
    expect(h.decorations).toHaveLength(0);
  });

  it("does nothing, and does not throw, where decorations are not available", () => {
    const h = host();
    h.term.registerDecoration = vi.fn(() => {
      throw new Error("proposed API");
    });
    registerAiMark(h.term);

    expect(() => h.oscHandlers.get(AI_MARK_OSC)?.("ai")).not.toThrow();
  });

  it("does nothing, and does not throw, for a terminal that has no parser", () => {
    const h = host();
    const bare: AiMarkHost = {
      buffer: h.term.buffer,
      registerMarker: h.term.registerMarker,
      registerDecoration: h.term.registerDecoration,
    };

    const mark = registerAiMark(bare);

    expect(() => mark.dispose()).not.toThrow();
    expect(h.oscHandlers.size).toBe(0);
  });

  it("can be taken away", () => {
    const h = host();
    const mark = registerAiMark(h.term);
    mark.dispose();
    expect(h.disposed).toEqual([AI_MARK_OSC]);
  });
});

describe("AI chip style (terminal.css)", () => {
  it("is a solid accent badge without a border, text on the accent surface", () => {
    const css = readFileSync(join(__dirname, "terminal.css"), "utf8");
    const rule = /\.srx-aimark\s*\{[^}]*\}/.exec(css)?.[0] ?? "";

    expect(rule).toMatch(/background:\s*var\(--srx-accent-primary\)/);
    expect(rule).toMatch(/color:\s*var\(--srx-accent-on\)/);
    expect(rule).toMatch(/border-radius:\s*3px/);
    expect(rule).toMatch(/font-weight:\s*600/);
    expect(rule).not.toMatch(/border:/);
  });
});
