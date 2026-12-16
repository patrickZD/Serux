import type { ITheme } from "@xterm/xterm";

// xterm.js paints on a canvas, so it cannot read CSS variables itself. This
// copies the --srx-term-* tokens of the active theme into an xterm theme.

const ANSI_NAMES = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;

export function readTerminalTheme(root: HTMLElement = document.documentElement): ITheme {
  const style = getComputedStyle(root);
  const read = (name: string): string => style.getPropertyValue(`--srx-term-${name}`).trim();

  const theme: ITheme = {
    background: read("bg"),
    foreground: read("fg"),
    cursor: read("cursor"),
    // The text under a block cursor, so the letter stays readable inside it.
    cursorAccent: read("cursor-accent"),
    selectionBackground: read("selection"),
    // xterm draws a 1px line on the left edge of the overview ruler (the scrollbar track that
    // carries the AI command ticks) and defaults it to pure white. Use the panel divider color.
    overviewRulerBorder: style.getPropertyValue("--srx-line").trim(),
  };
  ANSI_NAMES.forEach((name, index) => {
    theme[name] = read(`ansi-${index}`);
  });
  return theme;
}
