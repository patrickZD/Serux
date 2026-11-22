// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "terminal.css"), "utf-8");
const block = (selector: string): string => {
  const start = css.indexOf(`${selector} {`);
  return start < 0 ? "" : css.slice(start, css.indexOf("}", start));
};

// Maintainer feedback 2026-11-22: a colored border and colored text are enough; the light-blue ground goes.
describe("startup banner card", () => {
  it("keeps the solid colored border", () => {
    expect(block(".srx-banner-card")).toMatch(/border:\s*1\.5px solid var\(--srx-accent-primary\)/);
  });

  it("has no tinted background: the terminal's own ground shows through", () => {
    const card = block(".srx-banner-card");

    expect(card).not.toMatch(/color-mix/);
    expect(card).toMatch(/background:\s*transparent/);
  });
});
