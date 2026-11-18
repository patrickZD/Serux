import { describe, expect, it } from "vitest";

import { formatClock, FrameStamps, needsStamp, timeForLine, type StampTerminal } from "./lineTimes";

describe("formatClock", () => {
  it("shows hours, minutes, seconds and milliseconds in the given zone", () => {
    const ms = Date.UTC(2026, 10, 18, 4, 5, 6, 7);

    expect(formatClock(ms, 0)).toBe("04:05:06.007");
  });

  it("applies the zone offset in minutes, east of UTC being positive", () => {
    expect(formatClock(Date.UTC(2026, 10, 18, 22, 30, 0, 0), 8 * 60)).toBe("06:30:00.000");
  });

  it("pads every field", () => {
    expect(formatClock(Date.UTC(2026, 0, 1, 1, 2, 3, 4), 0)).toBe("01:02:03.004");
  });

  it("shows nothing for a line with no time", () => {
    expect(formatClock(null, 0)).toBe("");
  });
});

describe("timeForLine", () => {
  const stamps = [
    { line: 0, ms: 1000 },
    { line: 4, ms: 1016 },
    { line: 9, ms: 1032 },
  ];

  it("gives a line the time of the last stamp at or above it", () => {
    expect(timeForLine(stamps, 0)).toBe(1000);
    expect(timeForLine(stamps, 3)).toBe(1000);
    expect(timeForLine(stamps, 4)).toBe(1016);
    expect(timeForLine(stamps, 8)).toBe(1016);
    expect(timeForLine(stamps, 9)).toBe(1032);
    expect(timeForLine(stamps, 500)).toBe(1032);
  });

  it("has no time for a line above the first stamp", () => {
    expect(timeForLine([{ line: 5, ms: 1 }], 2)).toBeNull();
  });

  it("has no time when there are no stamps", () => {
    expect(timeForLine([], 0)).toBeNull();
  });
});

describe("needsStamp", () => {
  it("stamps the first batch", () => {
    expect(needsStamp(undefined, 0)).toBe(true);
  });

  it("does not stamp again while the cursor is still on the stamped line", () => {
    // A line that began in an earlier batch keeps its first time.
    expect(needsStamp({ line: 7, ms: 1 }, 7)).toBe(false);
  });

  it("stamps once the cursor has moved to a later line", () => {
    expect(needsStamp({ line: 7, ms: 1 }, 8)).toBe(true);
  });

  it("does not stamp above an existing stamp, which would break the order", () => {
    // A progress bar that moves the cursor up and overwrites an earlier row.
    expect(needsStamp({ line: 7, ms: 1 }, 5)).toBe(false);
  });
});

/** A terminal reduced to what the recorder uses, with markers that can be moved or lost. */
function fakeTerminal(options: { baseY?: number; cursorY?: number; alternate?: boolean } = {}) {
  const markers: Array<{ line: number; disposed: boolean; dispose: () => void }> = [];
  const state = { baseY: options.baseY ?? 0, cursorY: options.cursorY ?? 0, alternate: options.alternate ?? false };
  const term: StampTerminal = {
    buffer: {
      get active() {
        return { baseY: state.baseY, cursorY: state.cursorY, type: state.alternate ? "alternate" : "normal" } as const;
      },
    },
    registerMarker: () => {
      if (state.alternate) {
        return undefined;
      }
      const marker = {
        line: state.baseY + state.cursorY,
        disposed: false,
        dispose() {
          marker.line = -1;
          marker.disposed = true;
        },
      };
      markers.push(marker);
      return marker;
    },
  };
  return { term, state, markers };
}

describe("FrameStamps", () => {
  it("stamps the line the cursor is on with the batch time", () => {
    const { term, state } = fakeTerminal({ baseY: 2, cursorY: 3 });
    const stamps = new FrameStamps();

    stamps.record(term, 1000);

    expect(stamps.live()).toEqual([{ line: 5, ms: 1000 }]);
    state.cursorY = 4;
    stamps.record(term, 1016);
    expect(stamps.live()).toEqual([
      { line: 5, ms: 1000 },
      { line: 6, ms: 1016 },
    ]);
  });

  it("does not stamp a line twice: the first time of a partial line wins", () => {
    const { term, markers } = fakeTerminal({ cursorY: 2 });
    const stamps = new FrameStamps();

    stamps.record(term, 1000);
    stamps.record(term, 1016);

    expect(stamps.live()).toEqual([{ line: 2, ms: 1000 }]);
    expect(markers).toHaveLength(1);
  });

  it("does not stamp in the alternate screen, where a row is redrawn again and again", () => {
    const { term } = fakeTerminal({ alternate: true });
    const stamps = new FrameStamps();

    stamps.record(term, 1000);

    expect(stamps.live()).toEqual([]);
  });

  it("follows a marker when the terminal scrolls its lines", () => {
    const { term, markers } = fakeTerminal({ cursorY: 5 });
    const stamps = new FrameStamps();
    stamps.record(term, 1000);

    markers[0]!.line -= 2; // two lines scrolled off the top

    expect(stamps.live()).toEqual([{ line: 3, ms: 1000 }]);
  });

  it("forgets a stamp whose line was dropped from the scrollback", () => {
    const { term, state, markers } = fakeTerminal({ cursorY: 0 });
    const stamps = new FrameStamps();
    stamps.record(term, 1000);
    state.cursorY = 1;
    stamps.record(term, 1016);

    markers[0]!.dispose();

    expect(stamps.live()).toEqual([{ line: 1, ms: 1016 }]);
  });

  it("disposes every marker on clear", () => {
    const { term, state, markers } = fakeTerminal();
    const stamps = new FrameStamps();
    stamps.record(term, 1000);
    state.cursorY = 1;
    stamps.record(term, 1016);

    stamps.clear();

    expect(markers.every((m) => m.disposed)).toBe(true);
    expect(stamps.live()).toEqual([]);
  });

  it("keeps only as many markers as there are live lines, however many batches arrive", () => {
    const { term, state, markers } = fakeTerminal({ cursorY: 0 });
    const stamps = new FrameStamps();

    for (let i = 0; i < 50; i += 1) {
      state.cursorY = i;
      stamps.record(term, 1000 + i);
      // The oldest ten lines scroll out of the scrollback as new ones come.
      if (i >= 20) {
        markers[i - 20]!.dispose();
      }
    }

    expect(stamps.live().length).toBeLessThanOrEqual(21);
  });
});
