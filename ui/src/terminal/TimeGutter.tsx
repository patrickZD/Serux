import { dayOf, formatClock, formatDate, formatFull, timeForLine, type Stamp } from "./lineTimes";

/**
 * A column of host receive times beside the terminal (F-SER-05, T27). One cell
 * per visible row. Every stamped line shows the time its first byte arrived
 * (DESIGN.md 3.1.10); the rest of a wrapped line is empty. A time equal to the
 * millisecond to the one above it is drawn dimmer, never left out.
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
  gap,
}: {
  rows: number;
  /** Buffer line of the top row of the viewport. */
  firstLine: number;
  stamps: readonly Stamp[];
  zoneOffsetMinutes: number;
  hidden: boolean;
  /** Height of one terminal row in pixels, or undefined before it is measured. */
  rowHeightPx?: number;
  /**
   * The inline chat's gap in the rows: the buffer line it sits before, its height in rows,
   * and how far the rows were slid up. The column opens the same gap, so a time stays on
   * its row.
   */
  gap?: { line: number; rows: number; slidePx: number };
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
  let lastMs: number | null = null;
  const labels = cells.map((ms) => {
    if (ms === null) {
      return { text: "", same: false };
    }
    const day = dayOf(ms, zoneOffsetMinutes);
    const clock = formatClock(ms, zoneOffsetMinutes);
    const text = day === lastDay ? clock : `${formatDate(ms, zoneOffsetMinutes)} ${clock}`;
    // The row above is the last row that has a time: a wrapped row has none.
    const same = ms === lastMs;
    lastDay = day;
    lastMs = ms;
    return { text, same };
  });
  // The gap is before the cell at `at`; none when that row is not on the screen.
  const at = gap === undefined ? -1 : gap.line - firstLine;
  const open = gap !== undefined && typeof rowHeightPx === "number" && rowHeightPx > 0 && at >= 0 && at <= rows;
  const spacer = open ? (
    <span key="gap" data-testid="gutter-gap" style={{ height: gap.rows * rowHeightPx, flex: "none" }} />
  ) : null;
  // The rows slid up with the terminal's: the first element starts above the column.
  const lead = open ? { marginTop: -gap.slidePx } : undefined;
  const items = cells.map((ms, i) => (
    <span
      key={i}
      data-testid="gutter-cell"
      className={`srx-gutter__cell${labels[i]?.same === true ? " srx-gutter__cell--same" : ""}`}
      style={{ height: h }}
      title={ms === null ? undefined : formatFull(ms, zoneOffsetMinutes)}
    >
      {labels[i]?.text}
    </span>
  ));
  return (
    <div aria-hidden="true" data-testid="time-gutter" className="srx-gutter">
      <div className="srx-gutter__slide" style={lead}>
        {items.slice(0, open ? at : items.length)}
        {spacer}
        {open ? items.slice(at) : null}
      </div>
    </div>
  );
}
