import { useCallback, useEffect, useState, type CSSProperties } from "react";

import type { SplitterProps } from "./Splitter";

// DESIGN.md 3.1.6 and 3.6: widths are defaults the person can drag, kept in
// localStorage like the language and theme caches. No disk config is involved.
export const DEVBAR_RANGE = { min: 180, max: 360, def: 220 } as const;
export const AI_RANGE = { min: 320, max: 640, def: 380 } as const;
export const DEVBAR_WIDTH_KEY = "serux.layout.devbarWidth";
export const AI_WIDTH_KEY = "serux.layout.aiWidth";
/** The terminal column never gets narrower than this because of a drag. */
export const MIN_TERMINAL_PX = 360;
export const DEVBAR_RAIL_PX = 48;
export const AI_RAIL_PX = 36;

interface Range {
  readonly min: number;
  readonly max: number;
  readonly def: number;
}

/** A stored width, or the default when it is missing, not a number or out of range. */
export function readWidth(key: string, range: Range): number {
  try {
    const raw = localStorage.getItem(key);
    if (raw !== null && /^\d+(\.\d+)?$/.test(raw)) {
      const n = Number(raw);
      if (n >= range.min && n <= range.max) {
        return n;
      }
    }
  } catch {
    // Storage can be blocked; the default is fine.
  }
  return range.def;
}

export function writeWidth(key: string, value: number): void {
  try {
    localStorage.setItem(key, String(Math.round(value)));
  } catch {
    // Not remembering is acceptable.
  }
}

/** Min wins when the room left is smaller than the minimum. */
export function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), Math.max(min, max));
}

/** Upper bound for a bar: its own range, and what the window leaves after the other bar. */
export function limitFor(range: Range, windowWidth: number, otherPx: number): number {
  return Math.max(range.min, Math.min(range.max, windowWidth - MIN_TERMINAL_PX - otherPx));
}

interface LayoutInput {
  devbarCollapsed: boolean;
  aiVisible: boolean;
  aiCollapsed: boolean;
}

export interface PaneLayout {
  /** Custom properties for the element that holds both bars and the terminal column. */
  style: CSSProperties;
  /** Null while the bar is folded: there is nothing to drag. */
  devbar: SplitterProps | null;
  ai: SplitterProps | null;
}

/** Widths of the two side bars: stored raw, shown clamped to what the window allows. */
export function usePaneLayout({ devbarCollapsed, aiVisible, aiCollapsed }: LayoutInput): PaneLayout {
  const [devStored, setDevStored] = useState(() => readWidth(DEVBAR_WIDTH_KEY, DEVBAR_RANGE));
  const [aiStored, setAiStored] = useState(() => readWidth(AI_WIDTH_KEY, AI_RANGE));
  const [windowWidth, setWindowWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setWindowWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const aiMinTaken = !aiVisible ? 0 : aiCollapsed ? AI_RAIL_PX : AI_RANGE.min;
  const devMax = limitFor(DEVBAR_RANGE, windowWidth, aiMinTaken);
  const devWidth = clamp(devStored, DEVBAR_RANGE.min, devMax);
  const devTaken = devbarCollapsed ? DEVBAR_RAIL_PX : devWidth;
  const aiMax = limitFor(AI_RANGE, windowWidth, devTaken);
  const aiWidth = clamp(aiStored, AI_RANGE.min, aiMax);

  const onDev = useCallback((v: number) => {
    setDevStored(v);
    writeWidth(DEVBAR_WIDTH_KEY, v);
  }, []);
  const onAi = useCallback((v: number) => {
    setAiStored(v);
    writeWidth(AI_WIDTH_KEY, v);
  }, []);

  const style = { "--srx-devbar-w": `${devWidth}px`, "--srx-ai-w": `${aiWidth}px` } as CSSProperties;
  return {
    style,
    devbar: devbarCollapsed
      ? null
      : { value: devWidth, min: DEVBAR_RANGE.min, max: devMax, defaultValue: DEVBAR_RANGE.def, direction: 1, onChange: onDev },
    ai:
      !aiVisible || aiCollapsed
        ? null
        : { value: aiWidth, min: AI_RANGE.min, max: aiMax, defaultValue: AI_RANGE.def, direction: -1, onChange: onAi },
  };
}
