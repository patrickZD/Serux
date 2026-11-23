import { describe, expect, it } from "vitest";

import { findJumpLine } from "./jump";

const STAMPS = [
  { line: 0, ms: 1000 },
  { line: 10, ms: 5000 },
  { line: 20, ms: 9000 },
];

describe("findJumpLine", () => {
  it("finds the row by its text, folding white space", () => {
    expect(findJumpLine(["boot", "a   b\tc", "x"], "a b c", null, [])).toBe(1);
  });

  it("is null when the text is not in the buffer", () => {
    expect(findJumpLine(["boot"], "gone", null, STAMPS)).toBeNull();
    expect(findJumpLine(["boot"], "   ", null, STAMPS)).toBeNull();
  });

  it("with repeats takes the one whose receive time is nearest", () => {
    const lines = Array.from({ length: 25 }, (_, n) => (n === 2 || n === 12 || n === 22 ? "ping ok" : "-"));
    expect(findJumpLine(lines, "ping ok", 5200, STAMPS)).toBe(12);
    expect(findJumpLine(lines, "ping ok", 900, STAMPS)).toBe(2);
  });

  it("with repeats and no time takes the newest", () => {
    const lines = ["ping ok", "-", "ping ok"];
    expect(findJumpLine(lines, "ping ok", null, [])).toBe(2);
  });

  it("matches the start of a row that the screen wrapped", () => {
    const long = "x".repeat(200);
    expect(findJumpLine(["boot", long.slice(0, 80)], long, null, [])).toBe(1);
  });
});
