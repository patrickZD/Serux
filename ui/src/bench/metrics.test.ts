import { describe, expect, it } from "vitest";

import { percentile, summarizeFrames } from "./metrics";

describe("percentile", () => {
  it("returns the nearest-rank value regardless of input order", () => {
    const values = [50, 10, 40, 20, 30];

    expect(percentile(values, 50)).toBe(30);
    expect(percentile(values, 100)).toBe(50);
    expect(percentile(values, 0)).toBe(10);
  });

  it("does not modify its input", () => {
    const values = [3, 1, 2];
    percentile(values, 50);

    expect(values).toEqual([3, 1, 2]);
  });

  it("returns 0 for an empty list", () => {
    expect(percentile([], 95)).toBe(0);
  });
});

describe("summarizeFrames", () => {
  it("computes fps from frame timestamps in milliseconds", () => {
    const stamps = Array.from({ length: 61 }, (_, i) => i * (1000 / 60));
    const s = summarizeFrames(stamps);

    expect(s.fps).toBeCloseTo(60, 1);
    expect(s.frames).toBe(61);
    expect(s.longFrames).toBe(0);
  });

  it("counts frames longer than 50 ms and reports the worst gap", () => {
    const s = summarizeFrames([0, 16, 32, 132, 148]);

    expect(s.longFrames).toBe(1);
    expect(s.maxFrameMs).toBe(100);
    expect(s.p95FrameMs).toBe(100);
  });

  it("is all zero with fewer than two frames", () => {
    expect(summarizeFrames([])).toEqual({
      frames: 0,
      fps: 0,
      p95FrameMs: 0,
      maxFrameMs: 0,
      longFrames: 0,
    });
    expect(summarizeFrames([5]).fps).toBe(0);
  });
});
