import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { SuggestInput } from "./SuggestInput";

function Field({ suggestions, onKey }: { suggestions: string[]; onKey?: (key: string) => void }) {
  const [value, setValue] = useState("");
  return (
    // A dialog's own key handler: Esc here would close the whole form.
    <div onKeyDown={(e) => onKey?.(e.key)}>
      <label htmlFor="sw">Software</label>
      <SuggestInput id="sw" value={value} onChange={setValue} suggestions={suggestions} toggleLabel="Show suggestions" />
      <output data-testid="value">{value}</output>
    </div>
  );
}

const input = () => screen.getByRole("combobox", { name: "Software" });
const options = () => screen.queryAllByRole("option").map((o) => o.textContent);

describe("SuggestInput", () => {
  afterEach(cleanup);

  // The engine's own list for <datalist> cannot be styled and looks out of place
  // (maintainer 2026-11-28). The list is drawn here, in the app's colours.
  it("is a text field with no engine list", () => {
    const { container } = render(<Field suggestions={["JetPack 7.1"]} />);
    expect(container.querySelector("datalist")).toBeNull();
    expect(input().getAttribute("list")).toBeNull();
    expect(input().getAttribute("aria-expanded")).toBe("false");
  });

  it("shows the earlier values when the field is clicked", () => {
    render(<Field suggestions={["JetPack 6.2", "JetPack 7.1"]} />);
    fireEvent.click(input());
    expect(input().getAttribute("aria-expanded")).toBe("true");
    expect(options()).toEqual(["JetPack 6.2", "JetPack 7.1"]);
  });

  it("opens and closes from the chevron", () => {
    render(<Field suggestions={["JetPack 7.1"]} />);
    const toggle = screen.getByRole("button", { name: "Show suggestions" });
    fireEvent.mouseDown(toggle);
    expect(options()).toEqual(["JetPack 7.1"]);
    fireEvent.mouseDown(toggle);
    expect(options()).toEqual([]);
  });

  it("keeps the values that contain what was typed, in any case", () => {
    render(<Field suggestions={["JetPack 6.2", "JetPack 7.1", "Yocto 4.0"]} />);
    fireEvent.change(input(), { target: { value: "pack 7" } });
    expect(options()).toEqual(["JetPack 7.1"]);
  });

  it("shows no list when nothing matches or there is nothing to suggest", () => {
    render(<Field suggestions={["JetPack 7.1"]} />);
    fireEvent.change(input(), { target: { value: "zzz" } });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(input().getAttribute("aria-expanded")).toBe("false");
  });

  it("picks a value with the mouse and closes the list", () => {
    render(<Field suggestions={["JetPack 6.2", "JetPack 7.1"]} />);
    fireEvent.click(input());
    fireEvent.mouseDown(screen.getByRole("option", { name: "JetPack 7.1" }));
    expect(screen.getByTestId("value").textContent).toBe("JetPack 7.1");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("moves with the arrow keys and picks with Enter", () => {
    render(<Field suggestions={["JetPack 6.2", "JetPack 7.1"]} />);
    fireEvent.keyDown(input(), { key: "ArrowDown" });
    fireEvent.keyDown(input(), { key: "ArrowDown" });
    const active = input().getAttribute("aria-activedescendant");
    expect(active).not.toBeNull();
    expect(document.getElementById(active ?? "")?.textContent).toBe("JetPack 7.1");
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(screen.getByTestId("value").textContent).toBe("JetPack 7.1");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("closes only the list on Esc, not the dialog around it", () => {
    const onKey = vi.fn();
    render(<Field suggestions={["JetPack 7.1"]} onKey={onKey} />);
    fireEvent.click(input());
    fireEvent.keyDown(input(), { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(onKey).not.toHaveBeenCalled();

    // With the list closed, Esc is the dialog's again.
    fireEvent.keyDown(input(), { key: "Escape" });
    expect(onKey).toHaveBeenCalledWith("Escape");
  });

  it("lets Enter through when no value is highlighted, so the form can submit", () => {
    const onKey = vi.fn();
    render(<Field suggestions={["JetPack 7.1"]} onKey={onKey} />);
    fireEvent.click(input());
    fireEvent.keyDown(input(), { key: "Enter" });
    expect(onKey).toHaveBeenCalledWith("Enter");
  });

  it("closes when the field loses focus", () => {
    render(<Field suggestions={["JetPack 7.1"]} />);
    fireEvent.click(input());
    fireEvent.blur(input());
    expect(screen.queryByRole("listbox")).toBeNull();
  });
});
