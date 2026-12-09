import { createElement } from "react";

import { LUCIDE_NAMES, SHAPES } from "./lucide";

/**
 * The app's icons (DESIGN.md 3.1.14): Lucide line icons on a 24 px grid with a
 * 1.75 px round stroke, drawn as SVG so they scale and take the text colour
 * (`currentColor`) instead of depending on a font glyph, which some systems
 * draw as a colour emoji. The shapes are in `lucide.ts`, copied from the
 * official package; the names here are the app's own, so a caller says what the
 * icon is for, not which drawing it is.
 */
export type IconName = keyof typeof LUCIDE_NAMES;

/** Every name, for tests and previews. */
export const ICON_NAMES = Object.keys(LUCIDE_NAMES) as IconName[];

/** Decorative: the button around it carries the accessible name. */
export function Icon({ name, size = 16 }: { name: IconName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      data-icon={name}
    >
      {SHAPES[name].map(([tag, attrs], i) => createElement(tag, { key: i, ...attrs }))}
    </svg>
  );
}
