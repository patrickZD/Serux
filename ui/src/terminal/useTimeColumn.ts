import type { Terminal } from "@xterm/xterm";
import { useCallback, useEffect, useRef, useState } from "react";

import { FrameStamps, type Stamp, type StampTerminal } from "./lineTimes";

export interface TimeColumn {
  /** What the column draws now. */
  rows: number;
  firstLine: number;
  stamps: Stamp[];
  alternate: boolean;
  /** Height of one terminal row in pixels, measured from the DOM, or 0 before it is known. */
  rowHeightPx: number;
}

const EMPTY: TimeColumn = { rows: 0, firstLine: 0, stamps: [], alternate: false, rowHeightPx: 0 };

/**
 * Keeps the per-line time column up to date for one terminal (F-SER-05).
 *
 * Terminal bytes never go through React state (ADR-0013), so only the small
 * description of the column is state, and it is refreshed at most once per
 * animation frame however many batches arrive.
 *
 * `write` puts the time of a batch on the line the cursor is on, then writes the
 * bytes. The mark is made through an empty write with a callback: xterm parses
 * writes in order, so the callback runs after the earlier batches were parsed
 * and before this one is, and the cursor it reads is where this batch starts.
 */
export function useTimeColumn(enabled: boolean) {
  const stamps = useRef(new FrameStamps());
  const frame = useRef<number | null>(null);
  const lastHeight = useRef(0);
  const [column, setColumn] = useState<TimeColumn>(EMPTY);

  const refresh = useCallback((term: Terminal) => {
    if (frame.current !== null) {
      return;
    }
    frame.current = requestAnimationFrame(() => {
      frame.current = null;
      const active = term.buffer.active;
      // `element` is undefined before the terminal is opened and after it is
      // disposed, and the first row is missing until something is drawn.
      const row = term.element?.querySelector<HTMLElement>(".xterm-rows > div:not(.srx-inline-gap)");
      const measured = row ? row.getBoundingClientRect().height : 0;
      // A tab that is not shown is 0 by 0 and its rows read 0 px. Output that reaches it still
      // refreshes the column; keeping the last real height stops the times from shrinking to the
      // font's own height and the column's gap from closing until the tab is shown again.
      if (measured > 0) {
        lastHeight.current = measured;
      }
      const rowHeightPx = measured > 0 ? measured : lastHeight.current;
      const firstLine = active.viewportY;
      const lastLine = firstLine + term.rows - 1;
      setColumn({
        rows: term.rows,
        firstLine,
        stamps: stamps.current.liveRange(firstLine, lastLine),
        alternate: active.type === "alternate",
        rowHeightPx,
      });
    });
  }, []);

  const write = useCallback(
    (term: Terminal, bytes: Uint8Array, receivedAtMs: number) => {
      if (enabled) {
        // A terminal stand-in without a parser (a test) is simply not watched.
        stamps.current.watch(term as unknown as StampTerminal);
        term.write(new Uint8Array(0), () => stamps.current.record(term, receivedAtMs));
      }
      term.write(bytes, () => {
        if (enabled) {
          stamps.current.settle(term, receivedAtMs);
          refresh(term);
        }
      });
    },
    [enabled, refresh],
  );

  /** Drops every mark, as when the screen is cleared on a view change. */
  const reset = useCallback(() => {
    stamps.current.clear();
    setColumn(EMPTY);
  }, []);

  // Dev builds only (`npm run tauri dev`): lets the maintainer read how many time markers each
  // open terminal holds from the devtools console, for the T198 measurement. Not in a release.
  useEffect(() => {
    if (!import.meta.env.DEV) {
      return undefined;
    }
    const pending = stamps.current;
    const host = window as unknown as { __srxStampCounts?: Set<() => number> };
    const read = () => pending.liveCount();
    (host.__srxStampCounts ??= new Set()).add(read);
    return () => {
      host.__srxStampCounts?.delete(read);
    };
  }, []);

  useEffect(() => {
    const pending = stamps.current;
    return () => {
      pending.clear();
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
        frame.current = null;
      }
    };
  }, []);

  return { column, write, reset, refresh };
}
