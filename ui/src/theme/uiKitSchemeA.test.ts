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
