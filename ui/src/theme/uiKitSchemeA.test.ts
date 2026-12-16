// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const tokensCss = readFileSync(resolve(here, "tokens.css"), "utf-8");
const iconTsx = readFileSync(resolve(here, "Icon.tsx"), "utf-8");

// UI Kit scheme A (mockup 2026-12-09): verify new tokens and icon stroke.

const SCHEME_A_TOKENS = [
  "--srx-hover-bg",
  "--srx-selected-bg",
  "--srx-pressed-bg",
  "--srx-disabled-fg",
  "--srx-ctrl-border",
  "--srx-focus-ring",
  "--srx-focus-ring-w",
  "--srx-radius-sm",
  "--srx-radius-md",
] as const;

/** Extract all text inside data-theme="<t>" blocks. */
const themeBlocks = (css: string, theme: string): string => {
  const re = new RegExp(`data-theme="${theme}"\\]\\s*\\{([^}]+(?:\\{[^}]*\\}[^}]*)*)\\}`, "gs");
  const parts: string[] = [];
  for (const m of css.matchAll(re)) parts.push(m[0]);
  return parts.join("\n");
};

describe("UI Kit scheme A tokens", () => {
  it.each(SCHEME_A_TOKENS)("%s is defined in dark theme", (token) => {
    expect(themeBlocks(tokensCss, "dark")).toContain(token);
  });

  it.each(SCHEME_A_TOKENS)("%s is defined in light theme", (token) => {
    expect(themeBlocks(tokensCss, "light")).toContain(token);
  });
});

describe("icon stroke width", () => {
  it("uses 1.75 (scheme A, down from 2)", () => {
    expect(iconTsx).toContain('strokeWidth="1.75"');
  });

  it("does not use stroke width 2", () => {
    expect(iconTsx).not.toMatch(/strokeWidth="2"/);
  });
});

// The app-drawn list and the buttons of scheme A (mockup 2026-12-09) read these tokens.
const dialogCss = readFileSync(resolve(here, "dialog.css"), "utf-8");
const serialCss = readFileSync(resolve(here, "../serial/serial.css"), "utf-8");
const settingsCss = readFileSync(resolve(here, "../settings/settings.css"), "utf-8");

/** The declarations of the first rule whose selector is exactly `selector`. */
const rule = (css: string, selector: string): string => {
  // Plain string search: a rule starts at the selector at a line start and ends at the next brace.
  const starts = [`\n${selector} {`, `}\n${selector} {`];
  const text = `\n${css.replace(/\r\n/g, "\n")}`;
  for (const s of starts) {
    const at = text.indexOf(s);
    if (at >= 0) {
      const open = at + s.length;
      return text.slice(open, text.indexOf("}", open));
    }
  }
  return "";
};

describe("scheme A dropdown list", () => {
  const list = rule(dialogCss, ".srx-suggest__list");
  it("uses the panel background, control border, medium radius and shadow", () => {
    expect(list).toContain("var(--srx-bg-panel)");
    expect(list).toContain("var(--srx-ctrl-border)");
    expect(list).toContain("var(--srx-radius-md)");
    expect(list).toContain("var(--srx-shadow-md)");
  });
  it("lights only the active row, in the selected blue, with no accent bar", () => {
    const on = rule(dialogCss, ".srx-suggest__item--on");
    expect(on).toContain("var(--srx-selected-bg)");
    expect(on).not.toContain("var(--srx-hover-bg)");
    // One lit row at a time: the pointer sets the active row, :hover is not painted on its own.
    expect(dialogCss).not.toMatch(/\.srx-suggest__item:hover/);
    expect(dialogCss).not.toMatch(/\.srx-suggest__item[^{]*\{[^}]*border-left/);
  });
  it("marks the chosen row with bold text only, no background", () => {
    const chosen = rule(dialogCss, '.srx-suggest__item[aria-selected="true"]');
    expect(chosen).toContain("600");
    expect(chosen).not.toMatch(/background/);
    expect(chosen).not.toContain("accent-primary");
  });
});

describe("scheme A model list", () => {
  const aiCss = readFileSync(resolve(here, "../ai/ai.css"), "utf-8");
  it("lights the active row only and keeps the chosen row bold without a background", () => {
    expect(rule(aiCss, '.srx-ai__pickitem[data-lit]')).toContain("var(--srx-selected-bg)");
    expect(aiCss).not.toMatch(/\.srx-ai__pickitem:hover\s*\{/);
    expect(aiCss).not.toMatch(/button\.srx-ai__pickitem:hover/);
    const chosen = rule(aiCss, ".srx-ai__pickitem--on");
    expect(chosen).toContain("600");
    expect(chosen).not.toMatch(/background/);
  });
});

describe("scheme A port table", () => {
  it("highlights a hovered row and keeps the selected row stronger", () => {
    expect(rule(serialCss, ".srx-nf__port:not(.srx-nf__port--head):hover")).toContain("var(--srx-hover-bg)");
    const on = rule(serialCss, '.srx-nf__port[aria-pressed="true"]');
    expect(on).toContain("var(--srx-selected-bg)");
    expect(on).toContain("var(--srx-accent-primary)");
  });
});

describe("scheme A ghost button", () => {
  const act = rule(dialogCss, ".srx-nf__act");
  it("is neutral text in a control border, not bare accent text", () => {
    expect(act).toContain("var(--srx-fg-primary)");
    expect(act).toContain("var(--srx-ctrl-border)");
    expect(act).toContain("var(--srx-radius-sm)");
    expect(act).not.toContain("color: var(--srx-accent-primary)");
  });
  it("has hover, pressed and focus ring states", () => {
    expect(rule(dialogCss, ".srx-nf__act:hover")).toContain("var(--srx-hover-bg)");
    expect(rule(dialogCss, ".srx-nf__act:active")).toContain("var(--srx-pressed-bg)");
    expect(rule(dialogCss, ".srx-nf__act:focus-visible")).toContain("var(--srx-focus-ring)");
  });
});

describe("settings save path", () => {
  it("takes the UI font, not a forced monospace", () => {
    expect(rule(settingsCss, ".srx-set__path")).not.toContain("monospace");
    expect(rule(settingsCss, ".srx-set__path,\n.srx-set__num")).not.toContain("monospace");
  });
});
