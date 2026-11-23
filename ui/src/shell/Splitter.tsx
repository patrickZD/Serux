import { useEffect, useRef, type KeyboardEvent, type PointerEvent } from "react";

export const RESIZING_CLASS = "srx-resizing";
const STEP_PX = 16;
const BIG_STEP_PX = 64;

export interface SplitterProps {
  /** Current width of the bar this splitter resizes, in px. */
  value: number;
  min: number;
  max: number;
  defaultValue: number;
  /** 1 when moving right widens the bar (left bar), -1 when it narrows it (right bar). */
  direction: 1 | -1;
  onChange: (value: number) => void;
  /** Accessible name; the caller passes a translated string (RL-19). */
  label?: string;
}

const clampTo = (v: number, min: number, max: number) => Math.min(Math.max(v, min), Math.max(min, max));

/**
 * A vertical drag handle between two panes. It takes no room in the layout:
 * the hit area and highlight are painted over the neighbours (shell.css).
 * Pointer Events with capture, keyboard steps and double-click to reset.
 */
export function Splitter(props: SplitterProps) {
  const { value, min, max, defaultValue, direction, onChange, label } = props;
  const drag = useRef<{ x: number; start: number } | null>(null);
  const frame = useRef<number | null>(null);
  const pending = useRef<number | null>(null);

  const flush = () => {
    if (frame.current !== null) {
      cancelAnimationFrame(frame.current);
      frame.current = null;
    }
    if (pending.current !== null) {
      const v = pending.current;
      pending.current = null;
      onChange(v);
    }
  };
  const endDrag = () => {
    if (drag.current === null) {
      return;
    }
    flush();
    drag.current = null;
    document.documentElement.classList.remove(RESIZING_CLASS);
    // The terminals also watch their own box; this resize event covers the window listener.
    window.dispatchEvent(new Event("resize"));
  };
  // Unmounting mid-drag (a bar folding) must not leave the document locked.
  useEffect(
    () => () => {
      if (frame.current !== null) {
        cancelAnimationFrame(frame.current);
      }
      document.documentElement.classList.remove(RESIZING_CLASS);
    },
    [],
  );

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) {
      return;
    }
    drag.current = { x: e.clientX, start: value };
    // jsdom and some webviews lack pointer capture.
    e.currentTarget.setPointerCapture?.(e.pointerId);
    document.documentElement.classList.add(RESIZING_CLASS);
    e.preventDefault();
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d === null) {
      return;
    }
    pending.current = clampTo(d.start + direction * (e.clientX - d.x), min, max);
    // One layout per frame, so the terminals are not refit for every pixel.
    frame.current ??= requestAnimationFrame(() => {
      frame.current = null;
      flush();
    });
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? BIG_STEP_PX : STEP_PX;
    let next: number | null = null;
    if (e.key === "ArrowRight") {
      next = value + direction * step;
    } else if (e.key === "ArrowLeft") {
      next = value - direction * step;
    } else if (e.key === "Home") {
      next = min;
    } else if (e.key === "End") {
      next = max;
    }
    if (next !== null) {
      e.preventDefault();
      onChange(clampTo(next, min, max));
    }
  };

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={Math.round(value)}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      className="srx-splitter"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onLostPointerCapture={endDrag}
      onKeyDown={onKeyDown}
      onDoubleClick={() => onChange(clampTo(defaultValue, min, max))}
    />
  );
}
