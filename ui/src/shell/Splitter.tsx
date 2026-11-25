import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

export const RESIZING_CLASS = "srx-resizing";
const STEP_PX = 16;
const BIG_STEP_PX = 64;

export interface SplitterProps {
  /** Current size of the pane this splitter resizes, in px: a width, or a height when horizontal. */
  value: number;
  min: number;
  max: number;
  defaultValue: number;
  /**
   * 1 when moving right (or down) grows the pane, -1 when it shrinks it: a left
   * bar is 1, a right bar or a pane below the splitter is -1.
   */
  direction: 1 | -1;
  onChange: (value: number) => void;
  /** Accessible name; the caller passes a translated string (RL-19). */
  label?: string;
  /** `vertical` (default) sits between columns; `horizontal` between rows. */
  orientation?: "vertical" | "horizontal";
}

const clampTo = (v: number, min: number, max: number) => Math.min(Math.max(v, min), Math.max(min, max));

/** The key that grows the pane by one step when `direction` is 1, and the one that shrinks it. */
const KEYS = {
  vertical: { forward: "ArrowRight", back: "ArrowLeft", axis: "clientX" },
  horizontal: { forward: "ArrowDown", back: "ArrowUp", axis: "clientY" },
} as const;

/**
 * A drag handle between two panes. It takes no room in the layout: the hit
 * area and highlight are painted over the neighbours (shell.css). Pointer
 * Events with capture, keyboard steps and double-click to reset.
 */
export function Splitter(props: SplitterProps) {
  const { value, min, max, defaultValue, direction, onChange, label } = props;
  const orientation = props.orientation ?? "vertical";
  const keys = KEYS[orientation];
  const drag = useRef<{ at: number; start: number } | null>(null);
  // State, not the ref above: the highlight of this one splitter has to redraw.
  const [dragging, setDragging] = useState(false);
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
    setDragging(false);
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
    drag.current = { at: e[keys.axis], start: value };
    setDragging(true);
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
    pending.current = clampTo(d.start + direction * (e[keys.axis] - d.at), min, max);
    // One layout per frame, so the terminals are not refit for every pixel.
    frame.current ??= requestAnimationFrame(() => {
      frame.current = null;
      flush();
    });
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? BIG_STEP_PX : STEP_PX;
    let next: number | null = null;
    if (e.key === keys.forward) {
      next = value + direction * step;
    } else if (e.key === keys.back) {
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
      aria-orientation={orientation}
      aria-label={label}
      aria-valuenow={Math.round(value)}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      data-dragging={dragging ? "true" : undefined}
      className={orientation === "horizontal" ? "srx-splitter srx-splitter--h" : "srx-splitter"}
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
