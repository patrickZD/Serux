import { dayOf, formatClock, formatDate, formatFull, timeForLine, type Stamp } from "./lineTimes";

/**
 * Lines whose times are closer than this to the time last shown get no time of
 * their own: a command's answer arrives in a burst of batches a few tens of
 * milliseconds apart, and one time for the burst reads better than one per line.
 * The hover text of every timed line still has its own time.
 */
export const GROUP_GAP_MS = 1000;

/**
 * A column of host receive times beside the terminal (F-SER-05, T27). One cell
 * per visible row, with the time shown only on the first row of each stamp, and
 * only when it is at least `GROUP_GAP_MS` after the one shown before it.
 * `hidden` empties the column without unmounting it, so turning it on and off
 * does not resize the terminal.
 */
export function TimeGutter({
  rows,
  firstLine,
  stamps,
  zoneOffsetMinutes,
  hidden,
  rowHeightPx,
}: {
  rows: number;
  /** Buffer line of the top row of the viewport. */
  firstLine: number;
  stamps: readonly Stamp[];
  zoneOffsetMinutes: number;
  hidden: boolean;
  /** Height of one terminal row in pixels, or undefined before it is measured. */
  rowHeightPx?: number;
}) {
  const h =
    typeof rowHeightPx === "number" && Number.isFinite(rowHeightPx) && rowHeightPx > 0
      ? `${rowHeightPx}px`
      : "";
  if (hidden) {
    return <div aria-hidden="true" data-testid="time-gutter" className="srx-gutter srx-gutter--hidden" />;
  }
  // A stamp's time shows once, on the line the stamp sits on. Every other row
  // is empty, so a wrapped line does not get the time twice.
  const stampOnLine = new Map(stamps.map((s) => [s.line, s.ms]));
  const cells: Array<number | null> = [];
  for (let i = 0; i < rows; i += 1) {
    const line = firstLine + i;
    const owned = stampOnLine.get(line);
    if (owned !== undefined) {
      cells.push(owned);
    } else if (i === 0) {
      // The top row of the viewport inherits the last stamp above it.
      cells.push(timeForLine(stamps, line));
    } else {
      cells.push(null);
    }
  }
  // The date shows on the first timed row and wherever the day changes from the
  // last timed row above it (DESIGN.md 3.1.7); the hover text always has it all.
  let lastDay: number | null = null;
  let lastShown: number | null = null;
  const labels = cells.map((ms) => {
    if (ms === null) {
      return "";
    }
    const day = dayOf(ms, zoneOffsetMinutes);
    // A new day is always shown, whatever the gap: the date is what tells it.
    if (lastShown !== null && day === lastDay && ms >= lastShown && ms - lastShown < GROUP_GAP_MS) {
      return "";
    }
    lastShown = ms;
    const clock = formatClock(ms, zoneOffsetMinutes);
    const text = day === lastDay ? clock : `${formatDate(ms, zoneOffsetMinutes)} ${clock}`;
    lastDay = day;
    return text;
  });
  return (
    <div aria-hidden="true" data-testid="time-gutter" className="srx-gutter">
      {cells.map((ms, i) => (
        <span
          key={i}
          data-testid="gutter-cell"
          className="srx-gutter__cell"
          style={{ height: h }}
          title={ms === null ? undefined : formatFull(ms, zoneOffsetMinutes)}
        >
          {labels[i]}
        </span>
      ))}
    </div>
  );
}
