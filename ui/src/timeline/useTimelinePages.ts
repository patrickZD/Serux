// The loaded pages of the timeline list (DESIGN.md 3.1.21, AC-215). The list asks for the rows
// it is about to draw; a page is fetched once and kept until the filter or the session changes.
// When the backend appends rows the pages already loaded are fetched again in place, so the
// list does not blink.

import { useCallback, useEffect, useRef, useState } from "react";

import { timelinePage, type Filter, type TimelineRow } from "./api";
import { PAGE_ROWS, pagesFor } from "./windowing";

export interface Pages {
  /** Loaded rows by their index in the filtered list. */
  rows: ReadonlyMap<number, TimelineRow>;
  matched: number;
  total: number;
  indexing: boolean;
  unreadable: number;
  /** Asks for the rows `[from, to)` that are not loaded yet. */
  ensure: (from: number, to: number) => void;
}

const NONE = { matched: 0, total: 0, indexing: false, unreadable: 0 };

export function useTimelinePages(sessionName: string | null, filter: Filter, appended: number): Pages {
  const [rows, setRows] = useState<ReadonlyMap<number, TimelineRow>>(new Map());
  const [counts, setCounts] = useState(NONE);
  // Which pages were asked for, so a scroll event does not ask twice.
  const asked = useRef(new Set<number>());
  const generation = useRef(0);

  const load = useCallback(
    (offset: number, gen: number) => {
      if (sessionName === null) return;
      timelinePage(sessionName, offset, PAGE_ROWS, filter)
        .then((page) => {
          if (gen !== generation.current) return;
          setRows((old) => {
            const next = new Map(old);
            page.rows.forEach((row, k) => next.set(offset + k, row));
            return next;
          });
          setCounts({ matched: page.matched, total: page.total, indexing: page.indexing, unreadable: page.unreadable });
        })
        .catch(() => asked.current.delete(offset));
    },
    [sessionName, filter],
  );

  // A new session or filter starts over; the first page is always wanted.
  useEffect(() => {
    generation.current += 1;
    asked.current = new Set([0]);
    setRows(new Map());
    setCounts(NONE);
    load(0, generation.current);
  }, [load]);

  // New rows at the end: fetch the pages in use again, keep showing the old rows meanwhile.
  useEffect(() => {
    if (appended === 0) return;
    for (const offset of asked.current) load(offset, generation.current);
  }, [appended, load]);

  const ensure = useCallback(
    (from: number, to: number) => {
      for (const offset of pagesFor(from, to)) {
        if (!asked.current.has(offset)) {
          asked.current.add(offset);
          load(offset, generation.current);
        }
      }
    },
    [load],
  );

  return { rows, ...counts, ensure };
}
