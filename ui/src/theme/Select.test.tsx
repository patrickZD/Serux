import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { Select } from "./Select";

function Field({ onKey }: { onKey?: (key: string) => void }) {
  const [value, setValue] = useState("a");
  return (
    <div onKeyDown={(e) => onKey?.(e.key)}>
      <label htmlFor="s">Choice</label>
      <Select id="s" value={value} onChange={(e) => setValue(e.target.value)}>
        <option value="a">Alpha</option>
        <option value="b">Beta</option>
        <option value="c" disabled>
          Gamma
        </option>
      </Select>
      <output data-testid="value">{value}</output>
    </div>
  );
}

const field = () => screen.getByLabelText("Choice") as HTMLSelectElement;
// The native <option> elements are in the DOM too; only the drawn list counts here.
const list = () => screen.queryByRole("listbox");
const shown = () =>
  list() === null ? [] : within(list() as HTMLElement).getAllByRole("option").map((o) => o.textContent);
const inList = (text: string) => within(list() as HTMLElement).getByText(text);

// The engine draws a native select's open list in grey; the app draws its own (scheme A).
describe("Select", () => {
  afterEach(cleanup);

  it("keeps the native select, so a change event still reaches the caller", () => {
    render(<Field />);
    fireEvent.change(field(), { target: { value: "b" } });
    expect(screen.getByTestId("value").textContent).toBe("b");
  });

  it("opens an app-drawn list on mouse down instead of the engine list", () => {
    render(<Field />);
    expect(shown()).toEqual([]);
    // fireEvent returns false when the default action was prevented.
    expect(fireEvent.mouseDown(field())).toBe(false);
    expect(shown()).toEqual(["Alpha", "Beta", "Gamma"]);
    expect(screen.getByRole("listbox")).toBeTruthy();
  });

  it("picks an option, reports it through onChange and closes", () => {
    render(<Field />);
    fireEvent.mouseDown(field());
    fireEvent.mouseDown(inList("Beta"));
    expect(screen.getByTestId("value").textContent).toBe("b");
    expect(shown()).toEqual([]);
  });

  it("does not pick a disabled option", () => {
    render(<Field />);
    fireEvent.mouseDown(field());
    fireEvent.mouseDown(inList("Gamma"));
    expect(screen.getByTestId("value").textContent).toBe("a");
  });

  it("moves with the arrow keys and picks with Enter", () => {
    render(<Field />);
    fireEvent.keyDown(field(), { key: "ArrowDown" });
    expect(shown().length).toBe(3);
    fireEvent.keyDown(field(), { key: "ArrowDown" });
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(screen.getByTestId("value").textContent).toBe("b");
  });

  it("closes on Esc without letting the dialog see it", () => {
    const seen = vi.fn();
    render(<Field onKey={seen} />);
    fireEvent.mouseDown(field());
    fireEvent.keyDown(field(), { key: "Escape" });
    expect(shown()).toEqual([]);
    expect(seen).not.toHaveBeenCalled();
  });

  // One lit row at a time (user feedback 2026-12-10): the active row, not the chosen one.
  it("lights only the active row, starting on the chosen one", () => {
    render(<Field />);
    fireEvent.mouseDown(field());
    const lit = () => [...(list() as HTMLElement).querySelectorAll(".srx-suggest__item--on")];
    expect(lit()).toEqual([inList("Alpha")]);
    fireEvent.mouseEnter(inList("Beta"));
    expect(lit()).toEqual([inList("Beta")]);
    expect(inList("Alpha").getAttribute("aria-selected")).toBe("true");
  });
});
