// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "shell.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");
const tsx = readFileSync(resolve(here, "Home.tsx"), "utf-8");

/** The declarations of every rule whose selector list mentions `selector`. */
const rules = (selector: string): string[] => {
  const out: string[] = [];
  const pattern = /([^{}]+)\{([^{}]*)\}/g;
  for (const m of css.matchAll(pattern)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out;
};

// Maintainer feedback 2026-11-22: the home mark loses its blue tile; a thin border
// and the prompt in the terminal's colors remain, on the page's own ground.
describe("home mark (DESIGN.md 3.1.11)", () => {
  const frame = rules(".srx-home__mark .srx-home__frame").join("\n");

  it("has a transparent ground: no fill, tint or color-mix anywhere on the mark's shapes", () => {
    const all = [".srx-home__mark", ".srx-home__mark .srx-home__frame", ".srx-home__mark .srx-home__inner-frame"]
      .flatMap(rules)
      .join("\n");

    expect(all).not.toMatch(/color-mix/);
    expect(all).not.toMatch(/fill:\s+(?!none|transparent)/);
  });

  it("keeps a solid thin rounded border in the accent color", () => {
    expect(frame).toMatch(/stroke:\s*var\(--srx-accent-primary\)/);
    expect(frame).toMatch(/fill:\s*none/);
    expect(frame).toMatch(/stroke-width:\s*1\.5/);
  });

  it("draws the cursor as a block in the terminal cursor color", () => {
    expect(rules(".srx-home__cursor").join("\n")).toMatch(/fill:\s*var\(--srx-term-cursor\)/);
  });

  it("uses theme variables only: no literal colors on the mark", () => {
    const all = rules(".srx-home__mark").concat(rules(".srx-home__frame"), rules(".srx-home__cursor")).join("\n");

    expect(all).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgb\(|hsl\(/);
  });

  it("is drawn inline in Home.tsx from the prompt, the cursor and two frames", () => {
    for (const part of ["srx-home__frame", "srx-home__inner-frame", "srx-home__prompt", "srx-home__cursor"]) {
      expect(tsx).toContain(part);
    }
  });
});
