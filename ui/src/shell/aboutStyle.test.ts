// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "about.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

describe("about dialog copy button", () => {
  it("uses secondary style, not primary fill", () => {
    const main = rules(".srx-about__main");
    // Should not have accent-primary as background
    expect(main).not.toMatch(/background:\s*var\(--srx-accent-primary\)/);
  });
});

describe("about dialog developer line", () => {
  it("is smaller and muted", () => {
    const credit = rules(".srx-about__credit");
    expect(credit).toMatch(/font-size:\s*11/);
    expect(credit).toMatch(/color:\s*var\(--srx-fg-muted\)/);
  });
});

// Maintainer 2026-12-10: the About dialog is fixed in the middle, not moved, and its lines
// sit about a quarter closer than before (DESIGN.md 3.1.13).
describe("about dialog is fixed", () => {
  const source = readFileSync(resolve(here, "AboutDialog.tsx"), "utf-8");
  it("does not use the drag hook", () => {
    expect(source).not.toMatch(/useDraggable|DraggableCard/);
  });
  it("keeps Escape and the close button", () => {
    expect(source).toMatch(/Escape/);
    expect(source).toMatch(/srx-about__x/);
  });
});

describe("about dialog spacing", () => {
  const px = (selector: string, prop: string): number => {
    const m = new RegExp(String.raw`${prop}:\s*(\d+)px`).exec(rules(selector));
    return m === null ? Number.NaN : Number(m[1]);
  };
  it("has tighter gaps between the lines", () => {
    expect(px(".srx-about__mark", "margin-bottom")).toBeLessThanOrEqual(16);
    expect(px(".srx-about__version", "margin-top")).toBeLessThanOrEqual(7);
    expect(px(".srx-about__tagline", "margin-top")).toBeLessThanOrEqual(13);
    expect(px(".srx-about__main", "margin-top")).toBeLessThanOrEqual(22);
    expect(px(".srx-about__credit", "margin-top")).toBeLessThanOrEqual(13);
    expect(px(".srx-about__credit", "padding-top")).toBeLessThanOrEqual(13);
  });
});
