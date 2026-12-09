// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "shell.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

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

// Maintainer 2026-12-09 (again): the home page content sat high in the black window because the
// page was pinned to the top with a vh padding. DESIGN.md 3.1.11: centred on both axes, and from
// the top, scrollable, when the content is taller than the window.
describe("home page layout (DESIGN.md 3.1.11)", () => {
  const page = rules(".srx-home");
  const inner = rules(".srx-home__inner");

  it("is not pinned to the top of the window", () => {
    expect(page).not.toMatch(/align-items:\s*flex-start/);
    expect(page).not.toMatch(/padding:\s*\d+vh/);
  });

  it("centres the content with auto margins, which fall back to the top when it is too tall", () => {
    expect(inner).toMatch(/margin:\s*auto/);
  });
});
