// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "ai.css"), "utf8");

function rule(selector: string): string {
  const start = css.search(new RegExp(String.raw`(^|\n)${selector.replace(/[.[\]+*>]/g, (c) => "\\" + c)}\s*\{`));
  if (start < 0) {
    throw new Error(`rule not found: ${selector}`);
  }
  return css.slice(css.indexOf("{", start), css.indexOf("}", start));
}

describe("user message style (mockup figure 5)", () => {
  it("has no frame, background or radius on the message itself", () => {
    // No rule for the user message alone; the line above a new question (below)
    // is the separator between turns, not a frame of the message.
    expect(css).not.toMatch(/(^|\n)\.srx-ai__msg--user\s*\{/);
    expect(rule(".srx-ai__msg")).not.toMatch(/border|background/);
  });

  it("draws a 3px green bar on the left from the risk-R0 token", () => {
    const bar = rule(".srx-ai__msg--user::before");
    expect(bar).toMatch(/width:\s*3px/);
    expect(bar).toMatch(/var\(--srx-risk-r0\)/);
  });

  // Figure 15: a turn is one block; only a new FAE question gets the 1px line.
  it("separates a new FAE question from what came before with a 1px line", () => {
    const sep = rule(".srx-ai__list > * + .srx-ai__msg--user");
    expect(sep).toMatch(/border-top:\s*1px solid var\(--srx-line\)/);
  });
});
