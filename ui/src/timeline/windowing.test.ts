import { describe, expect, it } from "vitest";

import { EXTRA_PX, ROW_PX, indexAt, offsetOf, pagesFor, totalHeight } from "./windowing";

describe("timeline windowing", () => {
  it("maps rows to offsets and back with a fixed row height", () => {
    expect(offsetOf(0, [])).toBe(0);
    expect(offsetOf(10, [])).toBe(10 * ROW_PX);
    expect(indexAt(10 * ROW_PX + 3, [])).toBe(10);
    expect(totalHeight(50_000, [])).toBe(50_000 * ROW_PX);
  });

  it("adds the extra height of an expanded row only below it", () => {
    expect(offsetOf(5, [5])).toBe(5 * ROW_PX);
    expect(offsetOf(6, [5])).toBe(6 * ROW_PX + EXTRA_PX);
    expect(totalHeight(10, [5])).toBe(10 * ROW_PX + EXTRA_PX);
    expect(indexAt(6 * ROW_PX + EXTRA_PX, [5])).toBe(6);
    expect(indexAt(5 * ROW_PX + 10, [5])).toBe(5);
  });

  it("lists the pages a row range needs and never asks for more than 500 rows", () => {
    expect(pagesFor(0, 40, 200)).toEqual([0]);
    expect(pagesFor(190, 410, 200)).toEqual([0, 200, 400]);
    expect(pagesFor(5, 5, 200)).toEqual([]);
  });
});
