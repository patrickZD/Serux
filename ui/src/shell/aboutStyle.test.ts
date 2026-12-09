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
