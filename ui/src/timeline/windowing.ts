// Fixed-height windowing for the timeline list (DESIGN.md 3.1.21, AC-215). Pure.
// Every row is ROW_PX high; an expanded row is EXTRA_PX higher. `expanded` holds the indexes of
// the expanded rows, so a scan costs the number of expanded rows, not the number of rows.

/** `<TIMELINE_ROW_PX>`. */
export const ROW_PX = 28;
/** The height an expanded output block adds to its row. */
export const EXTRA_PX = 144;
/** Rows drawn beyond the visible range on each side. */
export const OVERSCAN = 20;
/** Rows per `timeline_page` request; the backend caps it at 500 (`<TIMELINE_PAGE_ROWS>`). */
export const PAGE_ROWS = 200;

/** Top edge of row `index`. */
export function offsetOf(index: number, expanded: readonly number[]): number {
  return index * ROW_PX + expanded.filter((i) => i < index).length * EXTRA_PX;
}

export function totalHeight(count: number, expanded: readonly number[]): number {
  return count * ROW_PX + expanded.filter((i) => i < count).length * EXTRA_PX;
}

/** The row that covers scroll position `top`. */
export function indexAt(top: number, expanded: readonly number[]): number {
  let index = Math.max(0, Math.floor(top / ROW_PX));
  // offsetOf grows with the index, so the first fit walking back is the row that covers `top`.
  while (index > 0 && offsetOf(index, expanded) > top) {
    index -= 1;
  }
  return index;
}

/** Start offsets of the pages that cover rows `[from, to)`. */
export function pagesFor(from: number, to: number, size: number = PAGE_ROWS): number[] {
  const pages: number[] = [];
  if (to <= from) {
    return pages;
  }
  for (let start = Math.floor(from / size) * size; start < to; start += size) {
    pages.push(start);
  }
  return pages;
}
