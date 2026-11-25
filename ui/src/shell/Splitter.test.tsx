import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { RESIZING_CLASS, Splitter } from "./Splitter";

// jsdom has no pointer capture and runs animation frames on a timer; make both explicit.
const captured: number[] = [];
let frames: Array<() => void> = [];
beforeEach(() => {
  captured.length = 0;
  frames = [];
  HTMLElement.prototype.setPointerCapture = (id: number) => {
    captured.push(id);
  };
  vi.stubGlobal("requestAnimationFrame", (cb: () => void) => {
    frames.push(cb);
    return frames.length;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {
    frames = [];
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  document.documentElement.classList.remove(RESIZING_CLASS);
});

const runFrames = () => {
  const run = frames;
  frames = [];
  run.forEach((f) => f());
};

function setup(over: Partial<React.ComponentProps<typeof Splitter>> = {}) {
  const onChange = vi.fn();
  render(
    <Splitter value={220} min={180} max={360} defaultValue={220} direction={1} onChange={onChange} label="Resize" {...over} />,
  );
  return { onChange, sep: screen.getByRole("separator") };
}

describe("Splitter aria and keyboard", () => {
  it("is a focusable vertical separator carrying its value and range", () => {
    const { sep } = setup();

    expect(sep.getAttribute("aria-orientation")).toBe("vertical");
    expect(sep.getAttribute("aria-valuenow")).toBe("220");
    expect(sep.getAttribute("aria-valuemin")).toBe("180");
    expect(sep.getAttribute("aria-valuemax")).toBe("360");
    expect(sep.getAttribute("aria-label")).toBe("Resize");
    expect(sep.tabIndex).toBe(0);
  });

  it("steps 16 px with the arrow keys and 64 px with Shift", () => {
    const { sep, onChange } = setup();

    fireEvent.keyDown(sep, { key: "ArrowRight" });
    fireEvent.keyDown(sep, { key: "ArrowLeft" });
    fireEvent.keyDown(sep, { key: "ArrowRight", shiftKey: true });
    fireEvent.keyDown(sep, { key: "ArrowLeft", shiftKey: true });

    expect(onChange.mock.calls.map((c) => c[0])).toEqual([236, 204, 284, 180]);
  });

  it("moves the other way for a bar on the right", () => {
    const { sep, onChange } = setup({ direction: -1, value: 440, min: 320, max: 640 });

    fireEvent.keyDown(sep, { key: "ArrowLeft" });
    fireEvent.keyDown(sep, { key: "ArrowRight" });

    expect(onChange.mock.calls.map((c) => c[0])).toEqual([456, 424]);
  });

  it("jumps to the limits with Home and End and never leaves them", () => {
    const { sep, onChange } = setup({ value: 355 });

    fireEvent.keyDown(sep, { key: "Home" });
    fireEvent.keyDown(sep, { key: "End" });
    fireEvent.keyDown(sep, { key: "ArrowRight", shiftKey: true });

    expect(onChange.mock.calls.map((c) => c[0])).toEqual([180, 360, 360]);
  });

  it("goes back to the default on double-click", () => {
    const { sep, onChange } = setup({ value: 300 });

    fireEvent.doubleClick(sep);

    expect(onChange).toHaveBeenCalledWith(220);
  });
});

describe("Splitter pointer drag", () => {
  it("widens a left bar when dragged right and reports once per frame", () => {
    const { sep, onChange } = setup();

    fireEvent.pointerDown(sep, { pointerId: 7, clientX: 100, button: 0 });
    expect(captured).toEqual([7]);
    expect(document.documentElement.classList.contains(RESIZING_CLASS)).toBe(true);
    fireEvent.pointerMove(sep, { pointerId: 7, clientX: 110 });
    fireEvent.pointerMove(sep, { pointerId: 7, clientX: 130 });
    expect(onChange).not.toHaveBeenCalled();
    runFrames();

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith(250);
  });

  it("widens a right bar when dragged left", () => {
    const { sep, onChange } = setup({ direction: -1, value: 440, min: 320, max: 640 });

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 500, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 450 });
    runFrames();

    expect(onChange).toHaveBeenCalledWith(490);
  });

  it("clamps to the range", () => {
    const { sep, onChange } = setup();

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 100, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 900 });
    runFrames();
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: -900 });
    runFrames();

    expect(onChange.mock.calls.map((c) => c[0])).toEqual([360, 180]);
  });

  it("flushes the last move and removes the state class on release", () => {
    const { sep, onChange } = setup();

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 100, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 120 });
    fireEvent.pointerUp(sep, { pointerId: 1 });

    expect(onChange).toHaveBeenCalledWith(240);
    expect(document.documentElement.classList.contains(RESIZING_CLASS)).toBe(false);
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 200 });
    runFrames();
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("ignores moves with no button down and clears the class when unmounted mid-drag", () => {
    const { sep, onChange } = setup();

    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 200 });
    runFrames();
    expect(onChange).not.toHaveBeenCalled();

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 100, button: 0 });
    cleanup();
    expect(document.documentElement.classList.contains(RESIZING_CLASS)).toBe(false);
  });

  // Prove-It: dragging one bar lit up every splitter in the window, because the
  // highlight followed the document-wide state class.
  it("marks only the splitter being dragged, not the others in the window", () => {
    render(
      <>
        <Splitter value={220} min={180} max={360} defaultValue={220} direction={1} onChange={vi.fn()} label="left" />
        <Splitter value={380} min={320} max={640} defaultValue={380} direction={-1} onChange={vi.fn()} label="right" />
      </>,
    );
    const left = screen.getByRole("separator", { name: "left" });
    const right = screen.getByRole("separator", { name: "right" });

    fireEvent.pointerDown(left, { pointerId: 1, clientX: 100, button: 0 });

    expect(left.getAttribute("data-dragging")).toBe("true");
    expect(right.hasAttribute("data-dragging")).toBe(false);

    fireEvent.pointerUp(left, { pointerId: 1 });

    expect(left.hasAttribute("data-dragging")).toBe(false);
  });

  it("works where setPointerCapture does not exist", () => {
    // @ts-expect-error simulating an environment without pointer capture
    delete HTMLElement.prototype.setPointerCapture;
    const { sep, onChange } = setup();

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 100, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 110 });
    runFrames();

    expect(onChange).toHaveBeenCalledWith(230);
  });
});

describe("Splitter, horizontal (AI composer height, DESIGN.md 3.6)", () => {
  // The composer sits at the bottom: dragging up (smaller clientY) makes it taller.
  const horizontal = {
    orientation: "horizontal" as const,
    direction: -1 as const,
    value: 88,
    min: 64,
    max: 480,
    defaultValue: 88,
  };

  it("is a horizontal separator with its own class", () => {
    const { sep } = setup(horizontal);

    expect(sep.getAttribute("aria-orientation")).toBe("horizontal");
    expect(sep.classList.contains("srx-splitter--h")).toBe(true);
  });

  it("grows when dragged up and follows the vertical pointer only", () => {
    const { sep, onChange } = setup(horizontal);

    fireEvent.pointerDown(sep, { pointerId: 1, clientX: 10, clientY: 500, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: 400, clientY: 460 });
    runFrames();

    expect(onChange).toHaveBeenCalledWith(128);
  });

  it("steps with the up and down keys and ignores left and right", () => {
    const { sep, onChange } = setup(horizontal);

    fireEvent.keyDown(sep, { key: "ArrowUp" });
    fireEvent.keyDown(sep, { key: "ArrowDown", shiftKey: true });
    fireEvent.keyDown(sep, { key: "ArrowLeft" });
    fireEvent.keyDown(sep, { key: "ArrowRight" });

    expect(onChange.mock.calls.map((c) => c[0])).toEqual([104, 64]);
  });
});
