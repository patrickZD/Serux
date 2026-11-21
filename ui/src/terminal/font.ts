// The terminal font (DESIGN.md 4.13.1, 3.1.10). xterm.js lays text out in a grid
// of equal cells, so the font has to be monospace; with the browser default the
// system picks a serif face for CJK text and the glyphs overlap their cells.

/**
 * The font the person asked for comes first, then the ones that look right for a
 * terminal and are on most machines, then CJK faces for Chinese text, and
 * `monospace` last so something always draws.
 *
 * "MesloLGM Nerd Font" is the first choice because it carries the symbols that
 * shell prompts use; where it is not installed the next one is used, with no
 * error.
 */
export const DEFAULT_FONT_STACK = [
  '"MesloLGM Nerd Font"',
  '"MesloLGM NF"',
  '"Cascadia Mono"',
  "Consolas",
  '"DejaVu Sans Mono"',
  '"Noto Sans Mono"',
  '"Liberation Mono"',
  "Menlo",
  '"Courier New"',
  '"Microsoft YaHei UI"',
  '"PingFang SC"',
  '"Noto Sans CJK SC"',
  "monospace",
] as const;

/** Line height as a multiple of the font size. Tall enough that descenders are not cut. */
export const LINE_HEIGHT = 1.2;

/**
 * The font-family value for xterm: the person's list (if any) followed by the
 * defaults, so a name that is not installed falls through to something real.
 */
export function terminalFontFamily(custom: string): string {
  const own = custom.trim();
  const base = DEFAULT_FONT_STACK.join(", ");
  if (own === "") {
    return base;
  }
  // One name is quoted, so "Source Code Pro" and names with digits work; a list
  // the person wrote with commas or quotes is taken as it is.
  const head = /[,"']/.test(own) ? own : `"${own}"`;
  return `${head}, ${base}`;
}
