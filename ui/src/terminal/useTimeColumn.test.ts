import { act, renderHook } from "@testing-library/react";
import type { Terminal } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useTimeColumn } from "./useTimeColumn";

// A terminal stand-in with one row element whose height the test sets: a tab that is not shown
// is 0 by 0, so its rows read 0 px tall.
function fakeTerm(height: { value: number }): Terminal {
  const element = document.createElement("div");
  const rows = document.createElement("div");
  rows.className = "xterm-rows";
  const row = document.createElement("div");
  row.getBoundingClientRect = () => ({ height: height.value }) as DOMRect;
  rows.appendChild(row);
  element.appendChild(rows);
  return {
    element,
    rows: 10,
    buffer: { active: { viewportY: 0, type: "normal" } },
  } as unknown as Terminal;
}

// Frames run when the test says so, as a browser runs them after the call returns.
const frames: FrameRequestCallback[] = [];
const runFrames = () => frames.splice(0).forEach((cb) => cb(0));
beforeEach(() => {
  frames.length = 0;
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => frames.push(cb));
  vi.stubGlobal("cancelAnimationFrame", () => {});
});
afterEach(() => vi.unstubAllGlobals());

describe("useTimeColumn row height", () => {
  it("measures the row height of the terminal", () => {
    const height = { value: 19 };
    const { result } = renderHook(() => useTimeColumn(true));

    act(() => {
      result.current.refresh(fakeTerm(height));
      runFrames();
    });

    expect(result.current.column.rowHeightPx).toBe(19);
  });

  // Output that reaches a hidden tab refreshes the column while every row reads 0 px. Keeping
  // that 0 drew the times at the font's own height, shorter than the rows, and closed the
  // column's gap under the inline chat until the next output after the tab was shown again.
  it("keeps the last real row height while the terminal is hidden", () => {
    const height = { value: 19 };
    const term = fakeTerm(height);
    const { result } = renderHook(() => useTimeColumn(true));
    act(() => {
      result.current.refresh(term);
      runFrames();
    });

    height.value = 0;
    act(() => {
      result.current.refresh(term);
      runFrames();
    });

    expect(result.current.column.rowHeightPx).toBe(19);
  });
});
