import { describe, expect, it } from "vitest";

import { DEFAULT_FONT_STACK, LINE_HEIGHT, terminalFontFamily } from "./font";

describe("terminalFontFamily (DESIGN.md 3.1.10)", () => {
  it("uses the default list when nothing is chosen, MesloLGM Nerd Font first", () => {
    const value = terminalFontFamily("");

    expect(value.startsWith('"MesloLGM Nerd Font"')).toBe(true);
    expect(value).toBe(DEFAULT_FONT_STACK.join(", "));
    expect(terminalFontFamily("   ")).toBe(value);
  });

  it("ends with monospace, so something always draws", () => {
    expect(DEFAULT_FONT_STACK.at(-1)).toBe("monospace");
  });

  it("has a Chinese face before monospace, so CJK text is not drawn in a serif", () => {
    const cjk = DEFAULT_FONT_STACK.findIndex((f) => f.includes("YaHei"));

    expect(cjk).toBeGreaterThan(0);
    expect(cjk).toBeLessThan(DEFAULT_FONT_STACK.length - 1);
  });

  it("puts a chosen font first, quoted, and keeps the defaults behind it", () => {
    expect(terminalFontFamily("Source Code Pro")).toBe(`"Source Code Pro", ${DEFAULT_FONT_STACK.join(", ")}`);
    expect(terminalFontFamily("  Fira Code ")).toMatch(/^"Fira Code", /);
  });

  it("takes a list the person wrote with commas or quotes as it is", () => {
    expect(terminalFontFamily("Iosevka, 'Sarasa Mono SC'")).toMatch(/^Iosevka, 'Sarasa Mono SC', "MesloLGM/);
  });

  it("leaves room under the text, so descenders are not cut", () => {
    expect(LINE_HEIGHT).toBeGreaterThanOrEqual(1.15);
  });
});
