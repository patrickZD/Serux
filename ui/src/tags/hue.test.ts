import { describe, expect, it } from "vitest";

import { HUE_DEGREES, SWATCH_COUNT, SWATCH_STEP, hueColor, swatchAt, swatchHue } from "./hue";

describe("hue", () => {
  it("is a wheel of 360 degrees with 24 swatches 15 degrees apart (ADR-0054 A1)", () => {
    expect(HUE_DEGREES).toBe(360);
    expect(SWATCH_STEP).toBe(15);
    expect(SWATCH_COUNT).toBe(24);
    expect(swatchHue(0)).toBe(0);
    expect(swatchHue(23)).toBe(345);
  });

  it("paints a hue from the theme's lightness and chroma, with no colour value of its own (ADR-0054 A3, RL-19)", () => {
    expect(hueColor(210)).toBe("oklch(var(--srx-tag-l) var(--srx-tag-c) 210)");
    expect(hueColor(0)).toBe("oklch(var(--srx-tag-l) var(--srx-tag-c) 0)");
    expect(hueColor(359)).toBe("oklch(var(--srx-tag-l) var(--srx-tag-c) 359)");
  });

  it("finds the swatch nearest to a hue, going round the wheel", () => {
    expect(swatchAt(255)).toBe(17);
    expect(swatchAt(0)).toBe(0);
    expect(swatchAt(7)).toBe(0);
    expect(swatchAt(8)).toBe(1);
    // 352 is 7 from the 345 swatch and 8 from 360, so it stays on 345; 353 goes round to 0.
    expect(swatchAt(352)).toBe(23);
    expect(swatchAt(353)).toBe(0);
    expect(swatchAt(359)).toBe(0);
  });
});
