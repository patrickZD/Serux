// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "sessionEnded.css"), "utf8");

/** The last rule with exactly this selector, as the page would apply it. */
function rule(selector: string): string {
  const escaped = selector.replace(/[.[\]+*>:()]/g, (c) => "\\" + c);
  const all = [...css.matchAll(new RegExp(String.raw`(^|\n)${escaped}\s*\{([^}]*)\}`, "g"))];
  const last = all[all.length - 1];
  if (last === undefined) {
    throw new Error(`rule not found: ${selector}`);
  }
  return last[2] ?? "";
}

// Maintainer 2026-12-02: the "session ended" block belongs in the middle of the terminal,
// not low in it. It still lets the mouse through around the card and takes no focus.
describe("the session ended block (DESIGN.md 3.1.18)", () => {
  it("is centred in the pane, both ways", () => {
    const block = rule(".srx-ended");
    expect(block).toMatch(/top:\s*0/);
    expect(block).toMatch(/bottom:\s*0/);
    expect(block).toMatch(/align-items:\s*center/);
    expect(block).toMatch(/justify-content:\s*center/);
  });

  it("still lets the mouse through around the card", () => {
    expect(rule(".srx-ended")).toMatch(/pointer-events:\s*none/);
    expect(rule(".srx-ended__card")).toMatch(/pointer-events:\s*auto/);
  });
});
