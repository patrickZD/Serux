import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

import { describe, expect, it } from "vitest";

const SRC = resolve(__dirname, "..");

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) {
      return sources(path);
    }
    return /\.(css|ts|tsx)$/.test(name) ? [path] : [];
  });
}

describe("source hygiene", () => {
  it("has no merge conflict markers in any stylesheet or source file", () => {
    const marked = sources(SRC)
      .filter((file) => !file.endsWith("stylesheetHygiene.test.ts"))
      .filter((file) => /^(<<<<<<<|>>>>>>>) /m.test(readFileSync(file, "utf8")));

    expect(marked.map((f) => f.slice(SRC.length + 1))).toEqual([]);
  });

  it("draws the checked menu item with the shared tick mask, not stray characters", () => {
    const css = readFileSync(join(SRC, "shell", "shell.css"), "utf8");
    // The tick column exists on every row (empty); the mask is painted only when checked.
    const column = /\.srx-menu__item::before\s*\{[^}]*\}/.exec(css)?.[0] ?? "";
    const rule = /\.srx-menu__item\[aria-checked="true"\]::before\s*\{[^}]*\}/.exec(css)?.[0] ?? "";

    expect(column).toContain('content: ""');
    expect(rule).toContain("var(--srx-tick-mask)");
  });
});
