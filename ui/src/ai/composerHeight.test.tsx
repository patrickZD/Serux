import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { Splitter } from "../shell/Splitter";
import { COMPOSER_HEIGHT_KEY, COMPOSER_RANGE, composerMax, useComposerHeight } from "./composerHeight";

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("requestAnimationFrame", (cb: () => void) => {
    cb();
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** A panel of a given height with the splitter and a box that takes the height. */
function Probe({ panelHeight }: { panelHeight: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const { height, splitter } = useComposerHeight(ref);
  return (
    <div
      ref={(el) => {
        ref.current = el;
        if (el !== null) {
          el.getBoundingClientRect = () => ({ height: panelHeight }) as DOMRect;
        }
      }}
    >
      <Splitter {...splitter} label="Resize" />
      <textarea data-testid="box" style={{ height }} />
    </div>
  );
}

const boxHeight = () => (screen.getByTestId("box") as HTMLTextAreaElement).style.height;

describe("composerMax", () => {
  it("is the range maximum when the panel is not measured yet", () => {
    expect(composerMax(0)).toBe(COMPOSER_RANGE.max);
  });

  it("keeps the input to 60 % of the panel, never below the minimum", () => {
    expect(composerMax(1000)).toBe(480);
    expect(composerMax(500)).toBe(300);
    expect(composerMax(80)).toBe(COMPOSER_RANGE.min);
  });
});

describe("useComposerHeight (DESIGN.md 3.6)", () => {
  it("starts at the default height", () => {
    render(<Probe panelHeight={900} />);

    expect(boxHeight()).toBe("88px");
  });

  it("grows when the splitter goes up and remembers the height", () => {
    render(<Probe panelHeight={900} />);
    const sep = screen.getByRole("separator");

    fireEvent.keyDown(sep, { key: "ArrowUp", shiftKey: true });

    expect(boxHeight()).toBe("152px");
    expect(localStorage.getItem(COMPOSER_HEIGHT_KEY)).toBe("152");
  });

  it("reads a stored height back and ignores one out of range", () => {
    localStorage.setItem(COMPOSER_HEIGHT_KEY, "200");
    render(<Probe panelHeight={900} />);
    expect(boxHeight()).toBe("200px");
    cleanup();

    localStorage.setItem(COMPOSER_HEIGHT_KEY, "9000");
    render(<Probe panelHeight={900} />);
    expect(boxHeight()).toBe("88px");
  });

  it("shows a stored height clamped to a short panel without rewriting it", () => {
    localStorage.setItem(COMPOSER_HEIGHT_KEY, "400");
    render(<Probe panelHeight={300} />);

    expect(boxHeight()).toBe("180px");
    expect(localStorage.getItem(COMPOSER_HEIGHT_KEY)).toBe("400");
  });

  it("goes back to the default on double-click", () => {
    localStorage.setItem(COMPOSER_HEIGHT_KEY, "300");
    render(<Probe panelHeight={900} />);

    act(() => {
      fireEvent.doubleClick(screen.getByRole("separator"));
    });

    expect(boxHeight()).toBe("88px");
  });
});
