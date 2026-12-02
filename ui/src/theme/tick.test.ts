import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

import { describe, expect, it } from "vitest";

import { SHAPES } from "./lucide";

const SRC = resolve(__dirname, "..");
const TICK_PATH = "M20 6 9 17l-5-5";

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      return sources(path);
    }
    return /\.(css|ts|tsx)$/.test(name) && !/\.test\.tsx?$/.test(name) ? [path] : [];
  });
}

describe("one tick style", () => {
  it("keeps the permission-menu tick path in Icon check", () => {
    expect(SHAPES.check).toEqual([["path", { d: TICK_PATH }]]);
  });

  it("has no tick glyph in the app except the terminal text banner", () => {
    const glyph = /[\u2713\u2714\u221a]|\\2713|\\2714|\\221a/i;
    const found = sources(SRC)
      .filter((file) => glyph.test(readFileSync(file, "utf8")))
      .map((file) => file.slice(SRC.length + 1).replaceAll("\\", "/"));

    // The banner is written into the terminal as text, so it keeps a character (DESIGN.md 3.1.3).
    expect(found).toEqual(["terminal/banner.ts"]);
  });

  it("uses the stroke width the permission menu draws (.srx-menu__mk svg)", () => {
    const shell = readFileSync(join(SRC, "shell", "shell.css"), "utf8");
    const width = /\.srx-menu__mk svg\s*\{[^}]*stroke-width:\s*([\d.]+)/.exec(shell)?.[1];
    const css = readFileSync(join(SRC, "theme", "tick.css"), "utf8");

    expect(css).toContain(`stroke-width='${width}'`);
  });

  it("styles every native checkbox once with the same tick", () => {
    const css = readFileSync(join(SRC, "theme", "tick.css"), "utf8");
    const rule = /input\[type="checkbox"\]:checked::before\s*\{[^}]*\}/.exec(css)?.[0] ?? "";

    expect(css).toMatch(/input\[type="checkbox"\]\s*\{[^}]*appearance:\s*none/);
    expect(rule).toContain("var(--srx-tick-mask)");
    expect(css).toContain("M20 6 9 17l-5-5");
    expect(css).toContain("--srx-accent-primary");
    expect(readFileSync(join(SRC, "main.tsx"), "utf8")).toContain("./theme/tick.css");
  });

  it("draws the menu-bar check with the shared tick, not a character", () => {
    const shell = readFileSync(join(SRC, "shell", "shell.css"), "utf8");
    const rule = /\.srx-menu__item\[aria-checked="true"\]::before\s*\{[^}]*\}/.exec(shell)?.[0] ?? "";

    expect(rule).toContain("var(--srx-tick-mask)");
  });
});
