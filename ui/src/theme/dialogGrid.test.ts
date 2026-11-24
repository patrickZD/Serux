// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(resolve(here, "dialog.css"), "utf8");

function escapeRe(text: string): string {
  return text.replace(/[.[\]*]/g, (c) => `\\${c}`);
}

/** The declaration block of the first rule whose selector list is exactly `selector`. */
function block(selector: string, from = 0): string {
  const re = new RegExp(String.raw`(^|\n)[ \t]*${escapeRe(selector)}\s*\{([^}]*)\}`, "g");
  re.lastIndex = from;
  const m = re.exec(css);
  if (m === null) {
    throw new Error(`rule not found: ${selector}`);
  }
  return m[2] ?? "";
}

describe("dialog form grid (mockup .g, DESIGN.md 3.1)", () => {
  it("uses fixed 96px label columns and a 16px column gap", () => {
    const g = block(".srx-nf__g");
    expect(g).toMatch(/grid-template-columns:\s*96px 1fr 96px 1fr;/);
    expect(g).toMatch(/gap:\s*14px 16px;/);
  });

  it("uses a single fixed 96px label column for the one-column forms", () => {
    expect(block(".srx-nf__g--one")).toMatch(/grid-template-columns:\s*96px 1fr;/);
  });

  // The device form is 400 px wide. A field wider than its column (a long
  // endpoint name, a long tag) must not widen the grid and scroll the body sideways.
  it("lets the one-column form's fields shrink to their column", () => {
    expect(block(".srx-nf__g--one > *")).toMatch(/min-width:\s*0;/);
  });

  it("wraps a long tag name inside its pill in a form instead of widening the form", () => {
    const pill = block(".srx-nf__tags .srx-tagpill");
    expect(pill).toMatch(/white-space:\s*normal;/);
    expect(pill).toMatch(/overflow-wrap:\s*anywhere;/);
    expect(pill).toMatch(/max-width:\s*100%;/);
  });

  it("keeps the 96px label column in the narrow-window layout", () => {
    const media = css.slice(css.indexOf("@media (max-width: 640px)"));
    expect(block(".srx-nf__g", css.indexOf("@media (max-width: 640px)"))).toMatch(/96px 1fr;/);
    expect(media).not.toMatch(/max-content/);
  });

  it("never sizes a label column to its content", () => {
    expect(css).not.toMatch(/grid-template-columns:[^;]*max-content/);
  });

  it("wraps a long label instead of cutting it", () => {
    const lb = block(".srx-nf__lb");
    expect(lb).toMatch(/overflow-wrap:\s*break-word;/);
    expect(lb).toMatch(/min-width:\s*0;/);
    expect(lb).not.toMatch(/nowrap|text-overflow|overflow:\s*hidden/);
  });
});
