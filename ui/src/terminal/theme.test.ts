import { afterEach, describe, expect, it } from "vitest";

import { readTerminalTheme } from "./theme";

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

describe("readTerminalTheme", () => {
  afterEach(() => {
    document.documentElement.removeAttribute("style");
  });

  it("maps the terminal tokens onto the xterm theme", () => {
    const style = document.documentElement.style;
    style.setProperty("--srx-term-bg", "#010203");
    style.setProperty("--srx-term-fg", "#040506");
    style.setProperty("--srx-term-cursor", "#070809");
    style.setProperty("--srx-term-selection", "#0a0b0c");

    const theme = readTerminalTheme();

    expect(theme.background).toBe("#010203");
    expect(theme.foreground).toBe("#040506");
    expect(theme.cursor).toBe("#070809");
    expect(theme.selectionBackground).toBe("#0a0b0c");
  });

  it("maps the sixteen ANSI tokens in standard order", () => {
    const style = document.documentElement.style;
    ANSI_NAMES.forEach((_, i) => style.setProperty(`--srx-term-ansi-${i}`, `#00000${i.toString(16)}`));

    const theme = readTerminalTheme();

    ANSI_NAMES.forEach((name, i) => {
      expect(theme[name], name).toBe(`#00000${i.toString(16)}`);
    });
  });

  // The overview ruler (scrollbar track with the AI command ticks) draws a 1px line on its left
  // edge in `overviewRulerBorder`, which xterm defaults to pure white: a white line down the
  // right side of the terminal. It must follow the theme's divider color instead.
  it("gives the overview ruler's edge line the divider color, never xterm's white default", () => {
    document.documentElement.style.setProperty("--srx-line", "#262b38");

    expect(readTerminalTheme().overviewRulerBorder).toBe("#262b38");
  });

  it("trims whitespace around custom property values", () => {
    document.documentElement.style.setProperty("--srx-term-bg", "  #112233 ");

    expect(readTerminalTheme().background).toBe("#112233");
  });
});
