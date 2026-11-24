import { useCallback, useEffect, useState, type RefObject } from "react";

import { clamp, readWidth } from "../shell/paneLayout";
import type { SplitterProps } from "../shell/Splitter";

// DESIGN.md 3.6 "输入框高度可拖动": a window layout preference kept in
// localStorage like the side bar widths. No disk config is involved.
export const COMPOSER_RANGE = { min: 64, max: 480, def: 88 } as const;
export const COMPOSER_HEIGHT_KEY = "serux.layout.composerHeight";
/** The input never takes more than this share of the panel, so the conversation stays visible. */
export const COMPOSER_MAX_SHARE = 0.6;

function writeHeight(value: number): void {
  try {
    localStorage.setItem(COMPOSER_HEIGHT_KEY, String(Math.round(value)));
  } catch {
    // Not remembering is acceptable.
  }
}

/** Upper bound for a panel of the given height: the range, and 60 % of the panel. */
export function composerMax(panelHeight: number): number {
  if (panelHeight <= 0) {
    // Not laid out yet (or jsdom): only the range applies.
    return COMPOSER_RANGE.max;
  }
  return Math.max(COMPOSER_RANGE.min, Math.min(COMPOSER_RANGE.max, Math.floor(panelHeight * COMPOSER_MAX_SHARE)));
}

export interface ComposerHeight {
  /** Height of the text box in px, already clamped to what the panel allows. */
  height: number;
  /** For the splitter above the composer. */
  splitter: SplitterProps;
}

/**
 * The stored height of the AI input box, shown clamped to the panel it sits in.
 * Clamping never rewrites the stored value: a taller window gets it back.
 */
export function useComposerHeight(panelRef: RefObject<HTMLElement | null>): ComposerHeight {
  const [stored, setStored] = useState(() => readWidth(COMPOSER_HEIGHT_KEY, COMPOSER_RANGE));
  const [panelHeight, setPanelHeight] = useState(0);

  useEffect(() => {
    const panel = panelRef.current;
    if (panel === null) {
      return;
    }
    const measure = () => setPanelHeight(panel.getBoundingClientRect().height);
    measure();
    // jsdom has no ResizeObserver; the window event still covers window resizes.
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(panel);
    window.addEventListener("resize", measure);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [panelRef]);

  const onChange = useCallback((v: number) => {
    setStored(v);
    writeHeight(v);
  }, []);

  const max = composerMax(panelHeight);
  const height = clamp(stored, COMPOSER_RANGE.min, max);
  return {
    height,
    // The composer is below the splitter: dragging up (direction -1) makes it taller.
    splitter: { value: height, min: COMPOSER_RANGE.min, max, defaultValue: COMPOSER_RANGE.def, direction: -1, orientation: "horizontal", onChange },
  };
}
