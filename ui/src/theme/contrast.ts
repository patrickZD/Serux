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

function gamma(linearChannel: number): number {
  const c = Math.min(1, Math.max(0, linearChannel));
  return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
}

/**
 * `oklch(l c h)` as #rrggbb, by the CSS Color 4 conversion (oklch -> oklab -> linear
 * sRGB -> sRGB). `l` is 0 to 1, `c` is the chroma, `h` is in degrees. A color outside
 * sRGB is clipped per channel, which is what a browser paints for it. Used to check
 * the contrast of tag hues without a browser (ADR-0054 A4).
 */
export function oklchToHex(l: number, c: number, h: number): string {
  const rad = (h * Math.PI) / 180;
  const a = c * Math.cos(rad);
  const b = c * Math.sin(rad);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  const rgb = [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
  return `#${rgb
    .map((channel) =>
      Math.round(gamma(channel) * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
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
