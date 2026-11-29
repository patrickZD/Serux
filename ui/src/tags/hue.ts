// A tag colour is a hue in degrees, 0 to 359 (ADR-0054). The theme supplies one
// lightness and one chroma (`--srx-tag-l`, `--srx-tag-c` in tokens.css), so no
// colour value is written here (RL-19).

/** Degrees round the wheel. */
export const HUE_DEGREES = 360;
/** The picker's swatches are this many degrees apart (ADR-0054 A1). */
export const SWATCH_STEP = 15;
/** How many swatches the picker has. */
export const SWATCH_COUNT = HUE_DEGREES / SWATCH_STEP;

/** The hue of swatch `index`, 0 to 23. */
export function swatchHue(index: number): number {
  return index * SWATCH_STEP;
}

/** The swatch nearest to `hue`, going round the wheel: 0 to 23. */
export function swatchAt(hue: number): number {
  return Math.round(hue / SWATCH_STEP) % SWATCH_COUNT;
}

/** A CSS color for `hue`, as a custom property value. */
export function hueColor(hue: number): string {
  return `oklch(var(--srx-tag-l) var(--srx-tag-c) ${hue})`;
}
