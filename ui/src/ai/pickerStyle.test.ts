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

// Mockup `.dd` and `.dd .it:hover`: the list on the panel colour, the row under the
// pointer on the raised colour in the accent (maintainer 2026-11-30).
describe("model picker list", () => {
  it("sits on the panel colour", () => {
    expect(rule(".srx-ai__picklist")).toMatch(/background:\s*var\(--srx-bg-panel\)/);
  });
  it("lights the one active row in the selected blue, not on :hover", () => {
    expect(rule(".srx-ai__pickitem[data-lit]")).toMatch(/background:\s*var\(--srx-selected-bg\)/);
    expect(css).not.toMatch(/\.srx-ai__pickitem:hover\s*\{/);
  });
});

// Figure 5 `.composer .row1`: the model chip, then @ and /, lined up with the input box.
describe("composer top row", () => {
  it("starts at the left edge of the input box", () => {
    expect(rule(".srx-ai__above")).toMatch(/padding:\s*0;/);
  });
  it("keeps @ and / next to the model, not pushed to the far end", () => {
    expect(rule(".srx-ai__above > .srx-ai__picker")).toMatch(/flex:\s*0 1 auto/);
  });
  it("keeps the no-device note a chip on the row, not a full-width bar", () => {
    expect(rule(".srx-ai__above > .srx-ai__nodev")).not.toMatch(/100%/);
  });
  it("draws the model as the lit chip of the figure, in the accent", () => {
    expect(rule(".srx-ai__pickbtn")).toMatch(/color:\s*var\(--srx-accent-primary\)/);
    expect(rule(".srx-ai__pickbtn")).toMatch(/border-radius:\s*14px/);
  });
});

// The model list showed both scrollbars with three rows: `overflow-y: auto` alone makes
// overflow-x compute to auto, and the hover tooltip (absolute, beside the row) widened and
// lengthened the scroll area. The list never scrolls sideways; the tooltip is fixed, so it
// is not part of any ancestor's scrollable overflow.
describe("model list scrollbars", () => {
  it("never scrolls sideways, in the list or in the submenu", () => {
    expect(rule(".srx-ai__picksub")).toMatch(/overflow-x:\s*hidden/);
    expect(rule(".srx-ai__picksub")).toMatch(/overflow-y:\s*auto/);
    expect(css).toMatch(/\.srx-ai__picklist\s*\{[^}]*overflow-x:\s*hidden/);
  });
  it("draws the tooltip fixed so it adds no scroll width or height", () => {
    expect(rule(".srx-ai__picktip")).toMatch(/position:\s*fixed/);
  });
  it("lets long model names shrink with an ellipsis, not widen the row", () => {
    expect(rule(".srx-ai__pickitem > b")).toMatch(/text-overflow:\s*ellipsis/);
  });
});
