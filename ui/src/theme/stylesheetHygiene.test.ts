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

  it("draws the checked menu item with a check mark, not stray characters", () => {
    const css = readFileSync(join(SRC, "shell", "shell.css"), "utf8");
    const rule = /\.srx-menu__item\[aria-checked="true"\]::before\s*\{[^}]*content:\s*"([^"]*)"/.exec(css);

    // Built from char codes: a backslash followed by digits is easy to garble on the way in.
    const escape = String.fromCharCode(92) + "2713";
    const mark = String.fromCharCode(0x2713);

    expect([escape, mark]).toContain(rule?.[1]);
  });
});
