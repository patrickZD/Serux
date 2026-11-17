// WCAG 2.x relative luminance and contrast, used to check AC-24 (4.5:1).

type Rgb = readonly [number, number, number];

function parseHex(hex: string): Rgb {
  const value = hex.trim().replace(/^#/, "");
  const full = value.length === 3 ? [...value].map((c) => c + c).join("") : value;
  if (!/^[0-9a-fA-F]{6}$/.test(full)) {
    throw new Error(`not a #rrggbb color: "${hex}"`);
  }
  return [
    parseInt(full.slice(0, 2), 16),
    parseInt(full.slice(2, 4), 16),
    parseInt(full.slice(4, 6), 16),
  ];
}

function linear(channel: number): number {
  const c = channel / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  const [r, g, b] = parseHex(hex);
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
}

/** WCAG contrast ratio between two #rrggbb colors, from 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const la = luminance(a);
  const lb = luminance(b);
  const [hi, lo] = la >= lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}

/** Blend `top` over `bottom` with `ratio` of `top`, as CSS color-mix does. */
export function mixColors(top: string, bottom: string, ratio: number): string {
  const t = parseHex(top);
  const b = parseHex(bottom);
  const channel = (i: 0 | 1 | 2): string =>
    Math.round(t[i] * ratio + b[i] * (1 - ratio))
      .toString(16)
      .padStart(2, "0");
  return `#${channel(0)}${channel(1)}${channel(2)}`;
}

/**
 * Read the --srx-* custom properties of one theme from tokens.css. Keys have
 * the `--srx-` prefix removed. A theme that is not defined yields an empty map.
 */
export function parseTokens(css: string, theme: "dark" | "light"): Map<string, string> {
  const tokens = new Map<string, string>();
  const block = new RegExp(`:root\\[data-theme="${theme}"\\]\\s*\\{([^}]*)\\}`, "g");
  for (const match of css.matchAll(block)) {
    for (const decl of (match[1] ?? "").matchAll(/--srx-([\w-]+)\s*:\s*([^;]+);/g)) {
      tokens.set(decl[1] ?? "", (decl[2] ?? "").trim());
    }
  }
  return tokens;
}
