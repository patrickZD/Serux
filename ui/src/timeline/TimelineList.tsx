import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { dateOf, rowKey, TimelineRowView, type RowViewProps } from "./TimelineRowView";
import type { Pages } from "./useTimelinePages";
import { OVERSCAN, ROW_PX, indexAt, offsetOf, totalHeight } from "./windowing";

/** jsdom and a hidden panel report no height; this many rows are drawn then. */
const FALLBACK_ROWS = 30;

type Handlers = Pick<RowViewProps, "onJumpConversation" | "onJumpTerminal">;

/** Indexes of the loaded rows whose key is expanded, ascending. */
function expandedIndexes(pages: Pages, expanded: ReadonlySet<string>): number[] {
  if (expanded.size === 0) return [];
  const out: number[] = [];
  pages.rows.forEach((row, index) => {
    if (expanded.has(rowKey(row))) out.push(index);
  });
  return out.sort((a, b) => a - b);
}

/**
 * The windowed list (DESIGN.md 3.1.21, AC-215): rows have a fixed height, so the scroll position
 * gives the row range; two spacers stand in for the rows that are not drawn.
 */
export function TimelineList({
  pages,
  expanded,
  onToggle,
  ...handlers
}: { pages: Pages; expanded: ReadonlySet<string>; onToggle: (key: string) => void } & Handlers) {
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 0 });
  const open = useMemo(() => expandedIndexes(pages, expanded), [pages, expanded]);
  const first = Math.max(0, indexAt(view.top, open) - OVERSCAN);
  const visible = view.height > 0 ? Math.ceil(view.height / ROW_PX) : FALLBACK_ROWS;
  const last = Math.min(pages.matched, indexAt(view.top, open) + visible + OVERSCAN);

  useLayoutEffect(() => {
    const el = box.current;
    if (el !== null) setView({ top: el.scrollTop, height: el.clientHeight });
  }, []);
  useEffect(() => pages.ensure(first, last), [pages.ensure, first, last]);

  const rows = [];
  for (let i = first; i < last; i += 1) {
    const row = pages.rows.get(i);
    if (row === undefined) continue;
    const prev = pages.rows.get(i - 1);
    const day = prev === undefined || dateOf(prev.ms) !== dateOf(row.ms) ? dateOf(row.ms) : null;
    const key = rowKey(row);
    rows.push(
      <TimelineRowView key={`${key}#${i}`} row={row} day={day} expanded={expanded.has(key)} onToggleExpand={() => onToggle(key)} {...handlers} />,
    );
  }
  const before = offsetOf(first, open);
  const after = Math.max(0, totalHeight(pages.matched, open) - offsetOf(last, open));
  return (
    <div
      className="srx-tl__list"
      ref={box}
      onScroll={(e) => setView({ top: e.currentTarget.scrollTop, height: e.currentTarget.clientHeight })}
    >
      <div style={{ height: before }} aria-hidden="true" />
      {rows}
      <div style={{ height: after }} aria-hidden="true" />
    </div>
  );
}
