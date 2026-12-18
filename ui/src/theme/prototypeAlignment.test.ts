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
  const escaped = selector.replace(/[.[\]()>+]/g, "\\$&");
  const start = css.search(new RegExp("^" + escaped + "\\s*\\{", "m"));
  if (start < 0) {
    throw new Error(`rule not found: ${selector}`);
  }
  return css.slice(css.indexOf("{", start) + 1, css.indexOf("}", start));
}

describe("S1: AI sidebar width", () => {
  it("defaults to 440px, taken from a variable the window can set (DESIGN.md 3.6, T188)", () => {
    const body = block(aiCss, ".srx-ai");
    expect(body).toMatch(/flex:\s*0 0 var\(--srx-ai-w,\s*440px\)/);
    expect(body).toMatch(/width:\s*var\(--srx-ai-w,\s*440px\)/);
  });

  it("gives the device bar the same treatment, default 220px", () => {
    const body = block(shellCss, ".srx-devbar");
    expect(body).toMatch(/flex:\s*0 0 var\(--srx-devbar-w,\s*220px\)/);
    expect(body).toMatch(/width:\s*var\(--srx-devbar-w,\s*220px\)/);
  });

  it("paints the separator over its neighbours without taking layout width", () => {
    const body = block(shellCss, ".srx-splitter");
    expect(body).toMatch(/width:\s*6px/);
    expect(body).toMatch(/cursor:\s*col-resize/);
    expect(body).toMatch(/margin:\s*0 -3px/);
    expect(body).toMatch(/flex:\s*none/);
    expect(shellCss).toMatch(/\.srx-splitter:hover[^{]*\{[^}]*--srx-accent-primary/);
    expect(shellCss).toMatch(/\.srx-resizing[^{]*\{[^}]*user-select:\s*none/);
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

describe("the selection bar (prototype figure 5, .sel-popover)", () => {
  const termCss = read("../terminal/terminal.css");

  it("is a small card with a border, a corner radius and a shadow", () => {
    const body = block(termCss, ".srx-selbar");
    expect(body).toMatch(/border:\s*1px solid var\(--srx-line\)/);
    expect(body).toMatch(/box-shadow:/);
  });

  it("has Ask AI as a solid accent button with the accent's own text color", () => {
    const body = block(termCss, ".srx-selbar__btn--main");
    expect(body).toMatch(/background:\s*var\(--srx-accent-primary\)/);
    expect(body).toMatch(/color:\s*var\(--srx-accent-on\)/);
  });

  it("has the other buttons as plain outlined ones on the raised ground", () => {
    const body = block(termCss, ".srx-selbar__btn");
    expect(body).toMatch(/background:\s*var\(--srx-bg-raised\)/);
    expect(body).toMatch(/border:\s*1px solid var\(--srx-line\)/);
  });

  it.each(["right", "above", "below"])("draws the arrow for the %s side", (side) => {
    expect(termCss).toContain(`.srx-selbar[data-side="${side}"]::before`);
  });
});

describe("the AI panel header (prototype figure 5, .pane-title .act)", () => {
  it("puts the icon buttons at the right end, 6px apart", () => {
    const body = block(aiCss, ".srx-ai__acts");
    expect(body).toMatch(/margin-left:\s*auto/);
    expect(body).toMatch(/gap:\s*6px/);
  });

  it("has no endpoint name rule any more", () => {
    expect(aiCss).not.toContain(".srx-ai__endpoint");
  });
});

describe("the history list (DESIGN.md 4.9.13, 2026-11-24): one dense line per conversation", () => {
  const historyCss = read("../ai/history.css");

  it("gives the time a fixed, muted column on the left", () => {
    const body = block(historyCss, ".srx-hist__time");
    expect(body).toMatch(/flex:\s*none/);
    expect(body).toMatch(/width:\s*64px/);
    expect(body).toMatch(/color:\s*var\(--srx-fg-muted\)/);
    expect(body).toMatch(/white-space:\s*nowrap/);
  });

  it("lets the title fill the rest on one line with an ellipsis", () => {
    const body = block(historyCss, ".srx-hist__title");
    expect(body).toMatch(/flex:\s*1/);
    expect(body).toMatch(/text-overflow:\s*ellipsis/);
    expect(body).toMatch(/white-space:\s*nowrap/);
  });

  it("highlights the selected row across its full width with the accent tint", () => {
    expect(block(historyCss, ".srx-hist__row--sel")).toMatch(
      /background:\s*color-mix\(in srgb, var\(--srx-accent-primary\) 14%, transparent\)/,
    );
  });

  it("writes the muted parts of the selected row in the primary colour, so they keep 4.5:1 on the tint", () => {
    const body = block(
      historyCss,
      ".srx-hist__row--sel .srx-hist__time,\n.srx-hist__row--sel .srx-hist__flag,\n.srx-hist__row--sel .srx-hist__snippet",
    );
    expect(body).toMatch(/color:\s*var\(--srx-fg-primary\)/);
  });

  it("shows the delete icon only on the hovered or selected row, or when it has the focus", () => {
    expect(block(historyCss, ".srx-hist__del")).toMatch(/opacity:\s*0/);
    const shown = block(historyCss, ".srx-hist__row:hover .srx-hist__del,\n.srx-hist__row--sel .srx-hist__del,\n.srx-hist__del:focus-visible");
    expect(shown).toMatch(/opacity:\s*1/);
  });
});

describe("the device bar rows and switches (prototype figure 5, .dev, .dgh, .devlist, .tpx-mode)", () => {
  it("pads a device row 8px 10px and sets the name at 13px, weight 600", () => {
    expect(block(shellCss, ".srx-devbar__dev")).toMatch(/padding:\s*8px 10px/);
    const name = block(shellCss, ".srx-devbar__name");
    expect(name).toMatch(/font-size:\s*13px/);
    expect(name).toMatch(/font-weight:\s*600/);
  });

  it("lights the unselected cell of the devices and topics switch under the pointer", () => {
    const body = block(shellCss, '.srx-devbar__pane:hover:not([aria-checked="true"])');
    expect(body).toMatch(/background:\s*var\(--srx-hover-bg\)/);
  });

  it("lights the unselected grouping key under the pointer too", () => {
    expect(block(shellCss, ".srx-devbar__mode:hover")).toMatch(/background:\s*var\(--srx-hover-bg\)/);
  });

  it("spaces the meta line like figure 5: dot 6px, icon 4px, middle dot 4px each side", () => {
    expect(block(shellCss, ".srx-devbar__conns .srx-dot")).toMatch(/margin-right:\s*6px/);
    expect(block(shellCss, ".srx-devbar__conns .srx-dot + svg")).toMatch(/margin-right:\s*4px/);
    expect(block(shellCss, ".srx-devbar__sep")).toMatch(/margin:\s*0 4px/);
  });

  it("keeps 12px between the first group header and the line above it, so its hover does not touch it", () => {
    expect(block(shellCss, ".srx-devbar__group:first-of-type")).toMatch(/padding-top:\s*12px/);
  });
});
