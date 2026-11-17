// Pure statistics for the throughput benchmark (T9, AC-56).

const LONG_FRAME_MS = 50;

export interface FrameSummary {
  frames: number;
  fps: number;
  p95FrameMs: number;
  maxFrameMs: number;
  longFrames: number;
}

/** Nearest-rank percentile, p in 0..100. Does not modify `values`. */
export function percentile(values: readonly number[], p: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const rank = Math.max(1, Math.ceil((p / 100) * sorted.length));
  return sorted[Math.min(rank, sorted.length) - 1] ?? 0;
}

/** Summarize requestAnimationFrame timestamps (milliseconds, ascending). */
export function summarizeFrames(stamps: readonly number[]): FrameSummary {
  const first = stamps[0];
  const last = stamps[stamps.length - 1];
  if (first === undefined || last === undefined || stamps.length < 2 || last <= first) {
    return { frames: stamps.length, fps: 0, p95FrameMs: 0, maxFrameMs: 0, longFrames: 0 };
  }
  const gaps = stamps.slice(1).map((t, i) => t - (stamps[i] ?? t));
  return {
    frames: stamps.length,
    fps: ((stamps.length - 1) * 1000) / (last - first),
    p95FrameMs: percentile(gaps, 95),
    maxFrameMs: Math.max(...gaps),
    longFrames: gaps.filter((g) => g > LONG_FRAME_MS).length,
  };
}
