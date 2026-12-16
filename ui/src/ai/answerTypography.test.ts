// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// Maintainer 2026-12-13: the proposals page was reviewed and three values adopted. The hover
// background is 9% in both themes, the streaming cursor is yellow, and paragraphs in an answer
// are 11px apart. Body size 13px and line height 1.65 were already in place (figure5Style.test.ts).
const here = dirname(fileURLToPath(import.meta.url));
const ai = readFileSync(resolve(here, "ai.css"), "utf8");
const tokens = readFileSync(resolve(here, "..", "theme", "tokens.css"), "utf8");

/** The last rule with exactly this selector: later rules win, as in the page. */
function rule(css: string, selector: string): string {
  const escaped = selector.replace(/[.[\]+*>:()]/g, (c) => "\\" + c);
  const all = [...css.matchAll(new RegExp(String.raw`(^|\n)${escaped}\s*\{([^}]*)\}`, "g"))];
  const last = all[all.length - 1];
  if (last === undefined) {
    throw new Error(`rule not found: ${selector}`);
  }
  return last[2] ?? "";
}

describe("hover background", () => {
  it("is 9% of the primary text colour in every theme", () => {
    const hovers = [...tokens.matchAll(/--srx-hover-bg:\s*color-mix\(in srgb, var\(--srx-fg-primary\) (\d+)%/g)];
    expect(hovers.map((m) => m[1])).toEqual(["9", "9"]);
  });
});

describe("streaming answer", () => {
  it("draws the cursor in the warn colour, which is yellow in both themes", () => {
    expect(rule(ai, ".srx-ai__caret")).toMatch(/background:\s*var\(--srx-warn\)/);
  });

  it("keeps 11px between the blocks of an answer", () => {
    expect(rule(ai, ".srx-md > * + *")).toMatch(/margin-top:\s*11px/);
  });
});
