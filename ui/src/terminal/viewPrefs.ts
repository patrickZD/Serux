import { useCallback, useState } from "react";

import type { ViewChoice } from "./ViewSwitch";

/** What a connection's terminal shows: text or HEX, the encoding, and the time column. */
export interface ViewPrefs {
  view: ViewChoice;
  showTimes: boolean;
}

/** Text, UTF-8, and no time column: the column is something the person turns on (maintainer 2026-12-04). */
export const DEFAULT_VIEW_PREFS: ViewPrefs = {
  view: { mode: "text", charset: "utf8" },
  showTimes: false,
};

/**
 * The display choices of every connection, kept above the terminal panels so the
 * status bar can show and change them (DESIGN.md 3.1.15). Remembered for the life
 * of the window only; nothing is written to disk.
 */
export function useViewPrefs() {
  const [byId, setById] = useState<Readonly<Record<string, ViewPrefs>>>({});

  const prefsOf = useCallback((id: string): ViewPrefs => byId[id] ?? DEFAULT_VIEW_PREFS, [byId]);

  const setView = useCallback((id: string, view: ViewChoice) => {
    setById((all) => ({ ...all, [id]: { ...(all[id] ?? DEFAULT_VIEW_PREFS), view } }));
  }, []);

  const setShowTimes = useCallback((id: string, showTimes: boolean) => {
    setById((all) => ({ ...all, [id]: { ...(all[id] ?? DEFAULT_VIEW_PREFS), showTimes } }));
  }, []);

  return { prefsOf, setView, setShowTimes };
}
