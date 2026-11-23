// @vitest-environment node
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import en from "./en.json";
import { keyProblems, scanSourceTree } from "./scan";
import zh from "./zh.json";

// DESIGN.md 4.16, RL-19, AC-24: these two checks run as part of `npm test`, so
// they also run in CI. They scan the real source tree, not fixtures.
const uiSrc = resolve(dirname(fileURLToPath(import.meta.url)), "..");

describe("i18n gate", () => {
  it("keeps en.json and zh.json on identical, non-empty key sets", () => {
    expect(keyProblems(en, zh)).toEqual([]);
  });

  it("finds no hardcoded user-facing text in ui/src", () => {
    const found = scanSourceTree(uiSrc).map((p) => `${p.file}:${p.line} ${p.text}`);

    expect(found).toEqual([]);
    // The scan reads every source file. It takes about a second alone and several when the
    // whole suite runs at once, so it gets more room than the default 5 s.
  }, 30_000);
});
