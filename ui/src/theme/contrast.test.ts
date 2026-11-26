// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { contrastRatio, mixColors, parseTokens } from "./contrast";

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "tokens.css"), "utf-8");

// AC-24: risk colors and tag text read at least 4.5:1 on every surface in both themes.
const MIN_RATIO = 4.5;
const SURFACES = ["bg-base", "bg-panel", "bg-raised", "bg-sunken"] as const;
const RISKS = ["risk-r0", "risk-r1", "risk-r2", "risk-r3", "warn"] as const;
const TAGS = [
  ...["violet", "pink", "teal", "indigo", "sand", "steel"].map((n) => `tag-${n}`),
  // ADR-0053, AC-184: the 24 hues of the tag palette, in both themes.
  ...Array.from({ length: 24 }, (_, n) => `tag-h${n}`),
];

describe("contrastRatio", () => {
  it("is 21 for black on white", () => {
    expect(contrastRatio("#000000", "#ffffff")).toBeCloseTo(21, 5);
  });

  it("is 1 for identical colors", () => {
    expect(contrastRatio("#336699", "#336699")).toBeCloseTo(1, 5);
  });

  it("does not depend on argument order", () => {
    expect(contrastRatio("#112233", "#ddeeff")).toBeCloseTo(contrastRatio("#ddeeff", "#112233"), 10);
  });
});

describe("mixColors", () => {
  it("returns the first color at ratio 1 and the second at ratio 0", () => {
    expect(mixColors("#102030", "#a0b0c0", 1)).toBe("#102030");
    expect(mixColors("#102030", "#a0b0c0", 0)).toBe("#a0b0c0");
  });

  it("blends channel by channel", () => {
    expect(mixColors("#000000", "#ffffff", 0.5)).toBe("#808080");
  });
});

describe("parseTokens", () => {
  it("reads custom properties from a selector block", () => {
    const tokens = parseTokens(':root[data-theme="dark"]{--srx-a:#112233;--srx-b: #445566;}', "dark");

    expect(tokens.get("a")).toBe("#112233");
    expect(tokens.get("b")).toBe("#445566");
  });

  it("returns an empty map for a theme that is not defined", () => {
    expect(parseTokens(":root{--srx-a:#000000;}", "light").size).toBe(0);
  });
});

describe.each(["dark", "light"] as const)("%s theme tokens", (theme) => {
  const tokens = parseTokens(css, theme);

  it("defines every required token group", () => {
    const names = [...tokens.keys()];
    for (const prefix of ["bg-", "fg-", "accent-", "risk-", "tag-", "term-"]) {
      expect(names.some((n) => n.startsWith(prefix)), `${theme} has no ${prefix}*`).toBe(true);
    }
  });

  it("defines the sixteen ANSI colors for the terminal", () => {
    for (let i = 0; i < 16; i += 1) {
      expect(tokens.has(`term-ansi-${i}`), `term-ansi-${i}`).toBe(true);
    }
  });

  it.each(RISKS)("%s reaches 4.5:1 on every surface", (risk) => {
    for (const surface of SURFACES) {
      const ratio = contrastRatio(tokens.get(risk) ?? "", tokens.get(surface) ?? "");
      expect(ratio, `${risk} on ${surface}`).toBeGreaterThanOrEqual(MIN_RATIO);
    }
  });

  // The history list writes a conversation title in the hue of its device, straight
  // on the panel and on the selected row's tint (DESIGN.md 4.9.13).
  it.each(TAGS)("%s text reaches 4.5:1 on the plain panel and on a selected history row", (tag) => {
    const color = tokens.get(tag) ?? "";
    const panel = tokens.get("bg-panel") ?? "";
    const selected = mixColors(tokens.get("accent-primary") ?? "", panel, 0.14);
    expect(contrastRatio(color, panel), `${tag} on bg-panel`).toBeGreaterThanOrEqual(MIN_RATIO);
    expect(contrastRatio(color, selected), `${tag} on a selected row`).toBeGreaterThanOrEqual(MIN_RATIO);
  });

  // The history time column is muted, which falls just under 4.5:1 on the dark selected
  // tint; history.css writes it in fg-primary on the selected row instead (2026-11-24).
  it("fg-primary reaches 4.5:1 on a selected history row", () => {
    const selected = mixColors(tokens.get("accent-primary") ?? "", tokens.get("bg-panel") ?? "", 0.14);
    expect(contrastRatio(tokens.get("fg-primary") ?? "", selected)).toBeGreaterThanOrEqual(MIN_RATIO);
  });

  it.each(TAGS)("%s text reaches 4.5:1 on its own tinted capsule", (tag) => {
    const color = tokens.get(tag) ?? "";
    for (const surface of SURFACES) {
      // The capsule is a 12% tint of the tag color over the surface (ADR-0041).
      const capsule = mixColors(color, tokens.get(surface) ?? "", 0.12);
      expect(contrastRatio(color, capsule), `${tag} on ${surface}`).toBeGreaterThanOrEqual(MIN_RATIO);
    }
  });

  it.each(["fg-primary", "fg-muted", "accent-primary"])("%s reaches 4.5:1 on every surface", (name) => {
    for (const surface of SURFACES) {
      const ratio = contrastRatio(tokens.get(name) ?? "", tokens.get(surface) ?? "");
      expect(ratio, `${name} on ${surface}`).toBeGreaterThanOrEqual(MIN_RATIO);
    }
  });
  it("keeps terminal foreground readable at 4.5:1 on the terminal background", () => {
    const bg = tokens.get("term-bg") ?? "";
    expect(contrastRatio(tokens.get("term-fg") ?? "", bg)).toBeGreaterThanOrEqual(MIN_RATIO);
  });

  // ANSI colors are chosen by the program that prints them, so the floor is 3:1
  // (WCAG large-text level). Black (0) and bright black (8) are exempt: they are
  // the conventional "invisible" and "dim" colors and sit close to the background.
  it.each([1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15])("term-ansi-%i reaches 3:1 on the terminal background", (i) => {
    const ratio = contrastRatio(tokens.get(`term-ansi-${i}`) ?? "", tokens.get("term-bg") ?? "");
    expect(ratio, `term-ansi-${i}`).toBeGreaterThanOrEqual(3);
  });
});
