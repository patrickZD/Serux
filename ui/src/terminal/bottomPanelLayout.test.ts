// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// jsdom has no layout, so the component tests cannot see a height that the browser ignores.
// This pins the CSS rule that makes the splitter's inline height take effect.
const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "bottomPanel.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

describe("bottom panel layout", () => {
  it("the body does not flex, so the height set by the splitter is used", () => {
    const body = rules(".srx-bottom__body");
    expect(body).toMatch(/flex:\s*none/);
    expect(body).not.toMatch(/flex:\s*1/);
  });
});
