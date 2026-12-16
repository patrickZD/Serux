// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// Maintainer 2026-12-13: not every icon needs a box behind it on hover. Icon-only buttons in the
// AI panel change colour and nothing more; menus, list rows, tabs and the bottom panel dock keep
// the tinted box (--srx-hover-bg).
const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "ai.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

/** Every rule whose selector list contains exactly this selector. */
function rulesOf(selector: string): string[] {
  const out: string[] = [];
  for (const m of css.matchAll(/(^|\n)([^{}\n][^{}]*)\{([^}]*)\}/g)) {
    if ((m[2] ?? "").split(",").some((s) => s.trim() === selector)) {
      out.push(m[3] ?? "");
    }
  }
  return out;
}

const ICON_BUTTONS = [
  ".srx-ai__chatnew:hover:not(:disabled)",
  ".srx-ai__chatx:hover:not(:disabled)",
  ".srx-ai__icon:hover:not(:disabled)",
  ".srx-ai__fbtn:hover",
];

describe("icon buttons in the AI panel", () => {
  it.each(ICON_BUTTONS)("%s turns the icon brighter and draws no box", (selector) => {
    const found = rulesOf(selector);
    expect(found.length).toBeGreaterThan(0);
    for (const body of found) {
      expect(body).toMatch(/color:\s*var\(--srx-fg-primary\)/);
      expect(body).not.toMatch(/background/);
    }
  });

  it("keeps a visible mark on the feedback button while it has the keyboard focus", () => {
    const found = rulesOf(".srx-ai__fbtn:focus-visible").join("\n");
    expect(found).toMatch(/outline|box-shadow/);
  });
});
