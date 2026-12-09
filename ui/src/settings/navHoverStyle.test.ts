// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "settings.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

/** The declarations of every rule whose selector list names `selector` exactly. */
const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

// Maintainer 2026-12-10: UI Kit scheme A — hover uses --srx-hover-bg, text stays fg-primary.
// The selected row keeps accent colours + left bar.
describe("settings navigation hover", () => {
  const hover = rules('.srx-set__nav button:not([aria-current="true"]):hover');

  it("tints a row the pointer is over, except the current one", () => {
    expect(hover).toMatch(/background:\s*var\(--srx-hover-bg\)/);
  });

  it("does not change text colour on hover (scheme A: text stays)", () => {
    expect(hover).not.toMatch(/\bcolor\b/);
  });

  it("draws the tint with theme variables only", () => {
    expect(hover).not.toMatch(/#[0-9a-f]{3,8}\b/i);
  });

  it("keeps the current row's own colours", () => {
    expect(rules('.srx-set__nav button[aria-current="true"]')).toMatch(/color:\s*var\(--srx-accent-primary\)/);
  });
});
