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

// Prove-It: the arrow of the selection bar is a rotated square in the panel
// color. It was painted over the left edge of "Ask AI" and cut a notch in it;
// on hover the button's filter lifted it above the arrow and the notch went.
describe("selection bar arrow", () => {
  it("is painted under the buttons, so it never cuts into the first one", () => {
    expect(block(".srx-selbar::before")).toMatch(/z-index:\s*-1/);
  });

  it("sits in a bar that is its own stacking context, so it stays above the bar's background", () => {
    const bar = block(".srx-selbar");
    expect(bar).toMatch(/position:\s*absolute/);
    expect(bar).toMatch(/z-index:\s*\d+/);
  });
});
