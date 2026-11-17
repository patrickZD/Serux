// @vitest-environment node
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

import { hardcodedColorProblems, scanColorTree } from "./colorScan";

const here = dirname(fileURLToPath(import.meta.url));
const uiSrc = resolve(here, "..");

describe("hardcodedColorProblems", () => {
  it("reports a hex color in a style object", () => {
    expect(hardcodedColorProblems("a.tsx", 'const s = { color: "#ff0000" };')).toHaveLength(1);
  });

  it("reports short hex and alpha hex colors", () => {
    expect(hardcodedColorProblems("a.tsx", 'const a = "#fff"; const b = "#11223344";')).toHaveLength(2);
  });

  it("reports rgb(), rgba() and hsl() functions", () => {
    const source = 'const a = "rgb(1,2,3)"; const b = "rgba(0,0,0,.5)"; const c = "hsl(10 20% 30%)";';

    expect(hardcodedColorProblems("a.tsx", source)).toHaveLength(3);
  });

  it("reports the line number of the match", () => {
    const problems = hardcodedColorProblems("a.tsx", 'const a = 1;\nconst b = "#abcdef";');

    expect(problems[0]?.line).toBe(2);
  });

  it("allows colors read from a --srx variable", () => {
    expect(hardcodedColorProblems("a.tsx", 'const s = { color: "var(--srx-fg-primary)" };')).toEqual([]);
  });

  it("does not mistake an issue reference or anchor for a color", () => {
    expect(hardcodedColorProblems("a.tsx", 'const link = "#section"; // see #123')).toEqual([]);
  });

  it("honors color-ignore on the same or previous line", () => {
    expect(hardcodedColorProblems("a.tsx", 'const a = "#fff"; // color-ignore')).toEqual([]);
    expect(hardcodedColorProblems("a.tsx", '// color-ignore\nconst a = "#fff";')).toEqual([]);
  });

  it("skips test files and fixtures", () => {
    expect(hardcodedColorProblems("a.test.tsx", 'const a = "#fff";')).toEqual([]);
    expect(hardcodedColorProblems("a.fixture.ts", 'const a = "#fff";')).toEqual([]);
  });
});

describe("color gate", () => {
  it("finds no hardcoded color in ui/src outside tokens.css (RL-19)", () => {
    const found = scanColorTree(uiSrc).map((p) => `${p.file}:${p.line} ${p.text}`);

    expect(found).toEqual([]);
  });
});
