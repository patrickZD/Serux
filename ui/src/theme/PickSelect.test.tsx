import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { PickSelect } from "./PickSelect";

const options = [
  { value: "", label: "Use the default endpoint" },
  { value: "main", label: "Claude" },
  { value: "lab", label: "Lab vLLM" },
];

function Field({ onKey, start = "" }: { onKey?: (key: string) => void; start?: string }) {
  const [value, setValue] = useState(start);
  return (
    // A dialog's own key handler: Esc here would close the whole form.
    <div onKeyDown={(e) => onKey?.(e.key)}>
      <label htmlFor="ep">Endpoint</label>
      <PickSelect id="ep" value={value} onChange={setValue} options={options} />
      <output data-testid="value">{value}</output>
    </div>
  );
}

const trigger = () => screen.getByRole("combobox", { name: "Endpoint" });
const shown = () => screen.queryAllByRole("option").map((o) => o.textContent);

// The engine's own list for <select> is grey and cannot be styled (maintainer 2026-11-28);
// this one is drawn in the app's colours, like the lists of the device form.
describe("PickSelect", () => {
  afterEach(cleanup);

  it("shows the chosen label, and no engine <select>", () => {
    const { container } = render(<Field start="lab" />);
    expect(trigger().textContent).toBe("Lab vLLM");
    expect(container.querySelector("select")).toBeNull();
    expect(trigger().getAttribute("aria-expanded")).toBe("false");
  });

  it("opens on a click with every option and the chosen one marked", () => {
    render(<Field start="main" />);
    fireEvent.click(trigger());
    expect(trigger().getAttribute("aria-expanded")).toBe("true");
    expect(shown()).toEqual(["Use the default endpoint", "Claude", "Lab vLLM"]);
    expect(screen.getByRole("option", { name: "Claude" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("option", { name: "Lab vLLM" }).getAttribute("aria-selected")).toBe("false");
  });

  it("picks with the mouse and closes", () => {
    render(<Field />);
    fireEvent.click(trigger());
    fireEvent.mouseDown(screen.getByRole("option", { name: "Lab vLLM" }));
    expect(screen.getByTestId("value").textContent).toBe("lab");
    expect(trigger().textContent).toBe("Lab vLLM");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("opens with the arrow keys, moves, and picks with Enter", () => {
    render(<Field start="main" />);
    fireEvent.keyDown(trigger(), { key: "ArrowDown" });
    expect(screen.getByRole("listbox")).toBeTruthy();
    fireEvent.keyDown(trigger(), { key: "ArrowDown" });
    fireEvent.keyDown(trigger(), { key: "Enter" });
    expect(screen.getByTestId("value").textContent).toBe("lab");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("closes only the list on Esc, not the dialog around it", () => {
    const onKey = vi.fn();
    render(<Field onKey={onKey} />);
    fireEvent.click(trigger());
    fireEvent.keyDown(trigger(), { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onKey).not.toHaveBeenCalled();
    fireEvent.keyDown(trigger(), { key: "Escape" });
    expect(onKey).toHaveBeenCalledWith("Escape");
  });

  it("closes when it loses the focus, and is drawn outside the dialog's scrolling body", () => {
    render(
      <div style={{ overflow: "auto" }} data-testid="body">
        <Field />
      </div>,
    );
    fireEvent.click(trigger());
    expect(screen.getByTestId("body").contains(screen.getByRole("listbox"))).toBe(false);
    fireEvent.blur(trigger());
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("lights only the active row, starting on the chosen one", () => {
    render(<Field start="main" />);
    fireEvent.click(trigger());
    const lit = () => document.querySelectorAll(".srx-suggest__item--on");
    expect([...lit()].map((o) => o.textContent)).toEqual(["Claude"]);
    fireEvent.mouseEnter(screen.getByText("Lab vLLM", { selector: "[role=option]" }));
    expect([...lit()].map((o) => o.textContent)).toEqual(["Lab vLLM"]);
  });
});
