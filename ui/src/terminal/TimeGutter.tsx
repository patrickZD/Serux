import { formatClock, timeForLine, type Stamp } from "./lineTimes";

/**
 * A column of host receive times beside the terminal (F-SER-05, T27). One cell
 * per visible row, with the time shown only on the first row of each stamp.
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
  return (
    <div aria-hidden="true" data-testid="time-gutter" className="srx-gutter">
      {cells.map((ms, i) => (
        <span
          key={i}
          data-testid="gutter-cell"
          className="srx-gutter__cell"
          style={{ height: h }}
        >
          {formatClock(ms, zoneOffsetMinutes)}
        </span>
      ))}
    </div>
  );
}
