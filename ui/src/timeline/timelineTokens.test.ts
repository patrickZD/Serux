import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

import { describe, expect, it } from "vitest";

const UI = resolve(__dirname, "..");
const read = (...p: string[]) => readFileSync(join(UI, ...p), "utf8");

describe("timeline colours (RL-19)", () => {
  // Every non-test source in the folder, so a file added later is covered too.
  const names = readdirSync(join(UI, "timeline")).filter((f) => /\.(tsx?|css)$/.test(f) && !/\.test\./.test(f));
  const files = names.map((f) => read("timeline", f));
  const tokens = read("theme", "tokens.css");

  it("uses only --srx-* variables that tokens.css defines", () => {
    const used = new Set(files.flatMap((src) => [...src.matchAll(/var\((--srx-[a-z0-9-]+)/g)].map((m) => m[1]!)));
    const undefinedOnes = [...used].filter((name) => !new RegExp(`${name}\s*:`).test(tokens));
    expect(undefinedOnes).toEqual([]);
  });

  it("writes no colour literal as a fallback in the timeline stylesheet", () => {
    expect(read("timeline", "timeline.css")).not.toMatch(/var\(--srx-[a-z0-9-]+,\s*#/);
    expect(read("timeline", "timeline.css")).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
  });
});
