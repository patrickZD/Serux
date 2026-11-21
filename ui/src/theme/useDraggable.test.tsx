import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { DRAGGING_CLASS, useDraggable } from "./useDraggable";

function Card() {
  const drag = useDraggable();
  return (
    <div data-testid="card" ref={drag.cardRef} style={drag.cardStyle}>
      <div data-testid="head" {...drag.handleProps}>
        <span>Title</span>
        <button type="button">Close</button>
      </div>
      <pre data-testid="text">some text</pre>
    </div>
  );
}

// jsdom lays nothing out, so the card is given a place: 200x100 at (300, 200)
// in a 1000x800 window.
function place(card: HTMLElement, translate: { x: number; y: number }) {
  card.getBoundingClientRect = () =>
    ({
      left: 300 + translate.x,
      top: 200 + translate.y,
      right: 500 + translate.x,
      bottom: 300 + translate.y,
      width: 200,
      height: 100,
    }) as DOMRect;
}

function offsetOf(card: HTMLElement) {
  const m = /(-?\d+)px (-?\d+)px/.exec(card.style.translate);
  return m === null ? { x: 0, y: 0 } : { x: Number(m[1]), y: Number(m[2]) };
}

function drag(from: HTMLElement, dx: number, dy: number) {
  const card = screen.getByTestId("card");
  place(card, offsetOf(card));
  fireEvent.mouseDown(from, { button: 0, clientX: 400, clientY: 210 });
  fireEvent.mouseMove(window, { clientX: 400 + dx, clientY: 210 + dy });
  fireEvent.mouseUp(window, { clientX: 400 + dx, clientY: 210 + dy });
}

beforeEach(() => {
  window.innerWidth = 1000;
  window.innerHeight = 800;
});

afterEach(cleanup);

describe("useDraggable (DESIGN.md 3.1.12)", () => {
  it("moves the card by as much as the header was moved", () => {
    render(<Card />);

    drag(screen.getByTestId("head"), 120, 60);

    expect(screen.getByTestId("card").style.translate).toBe("120px 60px");
  });

  it("starts at its own place, with no style of its own", () => {
    render(<Card />);

    expect(screen.getByTestId("card").getAttribute("style")).toBeNull();
  });

  it("keeps the whole card inside the window", () => {
    render(<Card />);

    drag(screen.getByTestId("head"), 5000, -5000);

    // Right edge at 1000 (moved 500), top edge at 0 (moved -200).
    expect(screen.getByTestId("card").style.translate).toBe("500px -200px");
  });

  it("carries on from where the last move left it", () => {
    render(<Card />);

    drag(screen.getByTestId("head"), 50, 0);
    drag(screen.getByTestId("head"), 30, 20);

    expect(screen.getByTestId("card").style.translate).toBe("80px 20px");
  });

  it("does not move when a button in the header is pressed", () => {
    render(<Card />);

    drag(screen.getByRole("button", { name: "Close" }), 100, 100);

    expect(screen.getByTestId("card").getAttribute("style")).toBeNull();
  });

  it("leaves text outside the handle to be selected", () => {
    render(<Card />);

    drag(screen.getByTestId("text"), 100, 100);

    expect(screen.getByTestId("card").getAttribute("style")).toBeNull();
  });

  it("moves only with the main button", () => {
    render(<Card />);
    const card = screen.getByTestId("card");
    place(card, { x: 0, y: 0 });

    fireEvent.mouseDown(screen.getByTestId("head"), { button: 2, clientX: 400, clientY: 210 });
    fireEvent.mouseMove(window, { clientX: 500, clientY: 300 });

    expect(card.getAttribute("style")).toBeNull();
  });

  it("stops following the pointer once the button is let go", () => {
    render(<Card />);

    drag(screen.getByTestId("head"), 40, 40);
    fireEvent.mouseMove(window, { clientX: 900, clientY: 700 });

    expect(screen.getByTestId("card").style.translate).toBe("40px 40px");
  });

  it("marks the window while moving, so no text is selected on the way", () => {
    render(<Card />);
    place(screen.getByTestId("card"), { x: 0, y: 0 });

    fireEvent.mouseDown(screen.getByTestId("head"), { button: 0, clientX: 400, clientY: 210 });
    expect(document.documentElement.classList.contains(DRAGGING_CLASS)).toBe(true);
    fireEvent.mouseUp(window);

    expect(document.documentElement.classList.contains(DRAGGING_CLASS)).toBe(false);
  });

  it("goes back to its first place when the window changes size", () => {
    render(<Card />);
    drag(screen.getByTestId("head"), 120, 60);

    act(() => {
      window.dispatchEvent(new Event("resize"));
    });

    expect(screen.getByTestId("card").style.translate).toBe("");
  });

  it("clears the moving mark if the dialog closes while it is held", () => {
    const { unmount } = render(<Card />);
    place(screen.getByTestId("card"), { x: 0, y: 0 });
    fireEvent.mouseDown(screen.getByTestId("head"), { button: 0, clientX: 400, clientY: 210 });

    unmount();

    expect(document.documentElement.classList.contains(DRAGGING_CLASS)).toBe(false);
  });
});
