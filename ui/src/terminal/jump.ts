import { timeForLine, type Stamp } from "./lineTimes";
import { findMatches } from "./search";

/** The most characters of a quoted row looked for; a longer row is wrapped on screen and only its start is a row. */
const PROBE_CHARS = 40;

const fold = (text: string) => text.replace(/\s+/g, " ").trim();

/**
 * The buffer line a quoted row is on now, found by its text, or `null` when it
 * is not in the buffer (it scrolled out). Repeats are told apart by the receive
 * time of the line (`atMs`, from the record) against the time column; without a
 * time the newest repeat is taken. A line number from the record is not used: it
 * does not count screen rows.
 */
export function findJumpLine(
  lines: readonly string[],
  rowText: string,
  atMs: number | null,
  stamps: readonly Stamp[],
): number | null {
  const probe = fold(rowText).slice(0, PROBE_CHARS).trim();
  if (probe === "") {
    return null;
  }
  const found = findMatches(lines.map(fold), probe, { regex: false, caseSensitive: false, limit: 5000 });
  if (!found.ok || found.matches.length === 0) {
    return null;
  }
  const rows = [...new Set(found.matches.map((m) => m.line))];
  const newest = rows[rows.length - 1] ?? null;
  if (atMs === null || rows.length === 1) {
    return newest;
  }
  let best = newest;
  let bestGap = Number.POSITIVE_INFINITY;
  for (const row of rows) {
    const ms = timeForLine(stamps, row);
    const gap = ms === null ? Number.POSITIVE_INFINITY : Math.abs(ms - atMs);
    if (gap < bestGap) {
      best = row;
      bestGap = gap;
    }
  }
  return best;
}
