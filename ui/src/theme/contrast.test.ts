// @vitest-environment node
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { contrastRatio, mixColors, oklchToHex, parseTokens } from "./contrast";

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "tokens.css"), "utf-8");

// AC-24: risk colors and tag text read at least 4.5:1 on every surface in both themes.
const MIN_RATIO = 4.5;
const SURFACES = ["bg-base", "bg-panel", "bg-raised", "bg-sunken"] as const;
const RISKS = ["risk-r0", "risk-r1", "risk-r2", "risk-r3", "warn"] as const;
const TAGS = ["violet", "pink", "teal", "indigo", "sand", "steel"].map((n) => `tag-${n}`);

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

describe("oklchToHex", () => {
  // Reference values from the CSS Color 4 conversion (oklch -> oklab -> linear sRGB -> sRGB).
  it("turns zero chroma into a grey of the same lightness", () => {
    expect(oklchToHex(0, 0, 0)).toBe("#000000");
    expect(oklchToHex(1, 0, 0)).toBe("#ffffff");
    expect(oklchToHex(0.5, 0, 123)).toBe("#636363");
  });

  it("matches known colors", () => {
    expect(oklchToHex(0.628, 0.2577, 29.23)).toBe("#ff0000");
    expect(oklchToHex(0.452, 0.313, 264.05)).toBe("#0000ff");
  });

  it("clips a color outside sRGB instead of overflowing a channel", () => {
    const hex = oklchToHex(0.9, 0.4, 142);
    expect(hex).toMatch(/^#[0-9a-f]{6}$/);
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

  // ADR-0054 A3, A4, AC-184: a tag colour is `oklch(l c hue)` with one lightness and one
  // chroma per theme, so every whole degree 0 to 359 is checked here in the same four
  // places as the six named colours: on every surface, on the selected history row, and
  // on its own 12% capsule. The line of 4.5:1 is not lowered; a failing hue is fixed in
  // `tag-l` / `tag-c` or in the per-hue table of tokens.css.
  it("tag-l and tag-c are numbers", () => {
    expect(Number(tokens.get("tag-l"))).toBeGreaterThan(0);
    expect(Number(tokens.get("tag-c"))).toBeGreaterThan(0);
  });

  it("every whole degree of a tag hue reaches 4.5:1 everywhere a tag is drawn", () => {
    const l = Number(tokens.get("tag-l"));
    const c = Number(tokens.get("tag-c"));
    const panel = tokens.get("bg-panel") ?? "";
    const selected = mixColors(tokens.get("accent-primary") ?? "", panel, 0.14);
    const failures: string[] = [];
    for (let hue = 0; hue < 360; hue += 1) {
      const color = oklchToHex(l, c, hue);
      const places: Array<[string, string]> = [
        ["selected row", selected],
        ...SURFACES.flatMap((s): Array<[string, string]> => {
          const surface = tokens.get(s) ?? "";
          return [
            [s, surface],
            [`${s} capsule`, mixColors(color, surface, 0.12)],
          ];
        }),
      ];
      for (const [place, background] of places) {
        const ratio = contrastRatio(color, background);
        if (ratio < MIN_RATIO) {
          failures.push(`${hue} deg on ${place}: ${ratio.toFixed(2)}`);
        }
      }
    }
    expect(failures, failures.slice(0, 8).join("; ")).toEqual([]);
  });

  it.each(["fg-primary", "fg-muted", "accent-primary"])("%s reaches 4.5:1 on every surface", (name) => {
    for (const surface of SURFACES) {
      const ratio = contrastRatio(tokens.get(name) ?? "", tokens.get(surface) ?? "");
      expect(ratio, `${name} on ${surface}`).toBeGreaterThanOrEqual(MIN_RATIO);
    }
  });

  // UI Kit scheme A: disabled text must stay readable at 4.5:1 on main surfaces.
  it("disabled-fg reaches 4.5:1 on every surface", () => {
    const dfg = tokens.get("disabled-fg") ?? "";
    for (const surface of SURFACES) {
      const ratio = contrastRatio(dfg, tokens.get(surface) ?? "");
      expect(ratio, `disabled-fg on ${surface}`).toBeGreaterThanOrEqual(MIN_RATIO);
    }
  });

  // UI Kit scheme A: control borders must reach 3:1 against surfaces (WCAG non-text contrast).
  it("ctrl-border reaches 3:1 on every surface", () => {
    const border = tokens.get("ctrl-border") ?? "";
    for (const surface of SURFACES) {
      const ratio = contrastRatio(border, tokens.get(surface) ?? "");
      expect(ratio, `ctrl-border on ${surface}`).toBeGreaterThanOrEqual(3);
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
