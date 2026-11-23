// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { contrastRatio, parseTokens } from "./contrast";

// Pins the values taken from the mockup (docs/mockups/serux-design.html, figure 5).
// ui-gaps.md S1, S2, S13, S14, S18: the mockup wins over the earlier numbers.
const here = dirname(fileURLToPath(import.meta.url));
const read = (rel: string) => readFileSync(resolve(here, rel), "utf-8").replace(/\r\n/g, "\n");
const tokensCss = read("tokens.css");
const shellCss = read("../shell/shell.css");
const aiCss = read("../ai/ai.css");

/** The declaration block of the first rule whose selector line is exactly `selector`. */
function block(css: string, selector: string): string {
  const escaped = selector.replace(/[.[\]()>]/g, "\\$&");
  const start = css.search(new RegExp("^" + escaped + "\\s*\\{", "m"));
  if (start < 0) {
    throw new Error(`rule not found: ${selector}`);
  }
  return css.slice(css.indexOf("{", start) + 1, css.indexOf("}", start));
}

describe("S1: AI sidebar width", () => {
  it("is 440px", () => {
    const body = block(aiCss, ".srx-ai");
    expect(body).toMatch(/flex:\s*0 0 440px/);
    expect(body).toMatch(/width:\s*440px/);
  });
});

describe("S2: terminal background", () => {
  const dark = parseTokens(tokensCss, "dark");
  const light = parseTokens(tokensCss, "light");

  it("is #05070a in the dark theme and #f8f9fb in the light theme", () => {
    expect(dark.get("term-bg")).toBe("#05070a");
    expect(light.get("term-bg")).toBe("#f8f9fb");
  });

  it("keeps the cursor accent equal to the background", () => {
    expect(dark.get("term-cursor-accent")).toBe("#05070a");
    expect(light.get("term-cursor-accent")).toBe("#f8f9fb");
  });

  it("keeps the selection visible against the background", () => {
    expect(contrastRatio(dark.get("term-selection") ?? "", dark.get("term-bg") ?? "")).toBeGreaterThan(1.2);
  });
});

describe("S14: status bar icon colors and spacing", () => {
  it.each([
    [".srx-statusbar__field--view > svg", "--srx-sb-view"],
    [".srx-statusbar__field--encoding > svg", "--srx-sb-encoding"],
    [".srx-statusbar__toggle > svg", "--srx-sb-toggle"],
    [".srx-statusbar__sessions > svg", "--srx-sb-sessions"],
  ])("%s reads %s", (selector, token) => {
    expect(block(shellCss, selector)).toContain(`color: var(${token})`);
  });

  it.each([
    ["dark", { view: "#b088ff", encoding: "#199e70", toggle: "#f5c07a", sessions: "#3987e5" }],
    ["light", { view: "#6940d6", encoding: "#14946a", toggle: "#a36810", sessions: "#2a78d6" }],
  ] as const)("defines the %s values from the mockup", (theme, want) => {
    const tokens = parseTokens(tokensCss, theme);
    expect(tokens.get("sb-view")).toBe(want.view);
    expect(tokens.get("sb-encoding")).toBe(want.encoding);
    expect(tokens.get("sb-toggle")).toBe(want.toggle);
    expect(tokens.get("sb-sessions")).toBe(want.sessions);
  });

  it.each(["dark", "light"] as const)(
    "keeps every %s status bar icon at 3:1 or more against the bar (WCAG non-text contrast)",
    (theme) => {
      const tokens = parseTokens(tokensCss, theme);
      const bar = tokens.get("bg-raised") ?? "";
      for (const name of ["sb-view", "sb-encoding", "sb-toggle", "sb-sessions"]) {
        expect(contrastRatio(tokens.get(name) ?? "", bar), name).toBeGreaterThanOrEqual(3);
      }
    },
  );

  it("spaces the bar and its groups by 10px", () => {
    expect(block(shellCss, ".srx-statusbar")).toMatch(/gap:\s*10px/);
    expect(block(shellCss, ".srx-statusbar__facts,\n.srx-statusbar__right")).toMatch(/gap:\s*10px/);
  });
});

describe("S13: device bar toggle", () => {
  it("is 22 by 22", () => {
    const body = block(shellCss, ".srx-devbar__toggle");
    expect(body).toMatch(/width:\s*22px/);
    expect(body).toMatch(/height:\s*22px/);
  });
});

describe("S18: title bar sizes", () => {
  it("uses the mockup brand size, menu padding, font size and window button width", () => {
    expect(block(shellCss, ".srx-titlebar__logo")).toMatch(/font-size:\s*13px/);
    expect(block(shellCss, ".srx-titlebar__btn,\n.srx-menu__title")).toMatch(/padding:\s*4px 10px/);
    expect(block(shellCss, ".srx-titlebar__btn,\n.srx-menu__title")).toMatch(/font-size:\s*12\.5px/);
    expect(block(shellCss, ".srx-winbtn")).toMatch(/width:\s*40px/);
  });

  it("paints the close button red with white text on hover, from tokens", () => {
    const body = block(shellCss, ".srx-winbtn--close:hover");
    expect(body).toContain("var(--srx-win-close-bg)");
    expect(body).toContain("var(--srx-win-close-fg)");
    for (const theme of ["dark", "light"] as const) {
      const tokens = parseTokens(tokensCss, theme);
      expect(tokens.get("win-close-bg")).toBe("#c83030");
      expect(tokens.get("win-close-fg")).toBe("#ffffff");
      expect(contrastRatio("#ffffff", tokens.get("win-close-bg") ?? "")).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("pane header height: the device bar, the tab bar and the AI panel line up", () => {
  const historyCss = read("../ai/history.css");

  it("has one height token of 36px", () => {
    expect(tokensCss).toMatch(/--srx-pane-head-h:\s*36px/);
  });

  it.each([
    ["the tab bar", shellCss, ".srx-tabs"],
    ["the device bar header", shellCss, ".srx-devbar__hd"],
    ["the AI panel header", aiCss, ".srx-ai__head"],
    ["the conversation history header", historyCss, ".srx-hist__head"],
  ])("sets the height of %s from that token", (_name, css, selector) => {
    const body = block(css, selector);
    expect(body).toMatch(/height:\s*var\(--srx-pane-head-h\)/);
    expect(body).toMatch(/box-sizing:\s*border-box/);
  });
});
