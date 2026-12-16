// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "settings.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

describe("settings dialog centering", () => {
  // Updated after style change: uppercase + letter-spacing removed, size 11→13.
  it("section headers are refined group labels", () => {
    const h3 = rules(".srx-set__main h3");
    expect(h3).toMatch(/font-size:\s*13/);
    expect(h3).toMatch(/font-weight:\s*600/);
    expect(h3).toMatch(/color:\s*var\(--srx-fg-muted\)/);
  });
});
