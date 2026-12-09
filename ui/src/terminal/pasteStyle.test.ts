// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "terminal.css"), "utf-8").replace(/\/\*[\s\S]*?\*\//g, "");

const rules = (selector: string): string => {
  const out: string[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1]?.split(",").some((s) => s.trim() === selector)) {
      out.push(m[2] ?? "");
    }
  }
  return out.join("\n");
};

describe("paste guard dialog", () => {
  it("is fixed-positioned for viewport centering", () => {
    const paste = rules(".srx-paste");
    expect(paste).toMatch(/position:\s*fixed/);
  });

  it("preview box has a bounded max-height with scroll", () => {
    const pre = rules(".srx-paste__pre");
    expect(pre).toMatch(/max-height/);
    expect(pre).toMatch(/overflow:\s*auto/);
  });
});
