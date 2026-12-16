import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { placeList, SuggestInput } from "./SuggestInput";

function Field({ suggestions, onKey, start = "" }: { suggestions: string[]; onKey?: (key: string) => void; start?: string }) {
  const [value, setValue] = useState(start);
  return (
    // A dialog's own key handler: Esc here would close the whole form.
    <div onKeyDown={(e) => onKey?.(e.key)}>
      <label htmlFor="sw">Software</label>
      <SuggestInput
        id="sw"
        value={value}
        onChange={setValue}
        suggestions={suggestions}
        toggleLabel="Show suggestions"
        create={{ label: (typed) => (typed === "" ? "+ New version" : `+ New version "${typed}"`), placeholder: "Type a new version" }}
      />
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
    expect(options()).toEqual(["JetPack 6.2", "JetPack 7.1", "+ New version"]);
  });

  it("opens and closes from the chevron", () => {
    render(<Field suggestions={["JetPack 7.1"]} />);
    const toggle = screen.getByRole("button", { name: "Show suggestions" });
    fireEvent.mouseDown(toggle);
    expect(options()).toEqual(["JetPack 7.1", "+ New version"]);
    fireEvent.mouseDown(toggle);
    expect(options()).toEqual([]);
  });

  it("keeps the values that contain what was typed, in any case", () => {
    render(<Field suggestions={["JetPack 6.2", "JetPack 7.1", "Yocto 4.0"]} />);
    fireEvent.change(input(), { target: { value: "pack 7" } });
    expect(options()).toEqual(["JetPack 7.1", '+ New version "pack 7"']);
  });

  // Without a way in, a person who sees only old values may not know a new one
  // can be typed (maintainer 2026-11-28). The last row says so, as the tag picker does.
  describe("the row that makes a new value", () => {
    it("is the only row when nothing matches", () => {
      render(<Field suggestions={["JetPack 7.1"]} />);
      fireEvent.change(input(), { target: { value: "Yocto 5" } });
      expect(options()).toEqual(['+ New version "Yocto 5"']);
    });

    it("is there when there is nothing to suggest yet", () => {
      render(<Field suggestions={[]} />);
      fireEvent.click(input());
      expect(options()).toEqual(["+ New version"]);
    });

    it("is not there when the text is one of the values already", () => {
      render(<Field suggestions={["JetPack 7.1"]} />);
      fireEvent.change(input(), { target: { value: "jetpack 7.1" } });
      expect(options()).toEqual(["JetPack 7.1"]);
    });

    it("keeps what was typed and closes the list", () => {
      render(<Field suggestions={["JetPack 7.1"]} />);
      fireEvent.change(input(), { target: { value: "Yocto 5" } });
      fireEvent.mouseDown(screen.getByRole("option", { name: '+ New version "Yocto 5"' }));
      expect(screen.getByTestId("value").textContent).toBe("Yocto 5");
      expect(screen.queryByRole("listbox")).toBeNull();
    });

    it("on an empty field closes the list and asks for the new value in the field", () => {
      render(<Field suggestions={["JetPack 7.1"]} />);
      fireEvent.click(input());
      expect(input().getAttribute("placeholder")).toBeNull();
      fireEvent.mouseDown(screen.getByRole("option", { name: "+ New version" }));
      expect(screen.queryByRole("listbox")).toBeNull();
      expect(input().getAttribute("placeholder")).toBe("Type a new version");
      expect(screen.getByTestId("value").textContent).toBe("");
    });

    it("is reached with the arrow keys and taken with Enter", () => {
      render(<Field suggestions={["JetPack 7.1"]} />);
      fireEvent.change(input(), { target: { value: "Yocto" } });
      fireEvent.keyDown(input(), { key: "ArrowDown" });
      fireEvent.keyDown(input(), { key: "Enter" });
      expect(screen.getByTestId("value").textContent).toBe("Yocto");
      expect(screen.queryByRole("listbox")).toBeNull();
    });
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

describe("where the list opens", () => {
  afterEach(cleanup);

  // The list is drawn outside the dialog, so the dialog's scrolling body cannot cut
  // it off (maintainer 2026-11-28: the last row was half hidden).
  const field = { top: 500, bottom: 530, left: 120, width: 240 };

  it("opens under the field when there is room", () => {
    expect(placeList(field, 900)).toEqual({ top: 534, left: 120, width: 240, maxHeight: 180 });
  });

  it("is only as tall as the room under the field", () => {
    expect(placeList(field, 700)).toEqual({ top: 534, left: 120, width: 240, maxHeight: 158 });
  });

  it("opens above the field when there is more room there and little under it", () => {
    expect(placeList(field, 600)).toEqual({ bottom: 104, left: 120, width: 240, maxHeight: 180 });
  });

  it("is drawn outside the dialog's scrolling body", () => {
    render(
      <div style={{ overflow: "auto" }} data-testid="body">
        <Field suggestions={["JetPack 7.1"]} />
      </div>,
    );
    fireEvent.click(input());
    expect(screen.getByTestId("body").contains(screen.getByRole("listbox"))).toBe(false);
  });

  // aria-selected marks the value in the field; the lit row is the active one (2026-12-10).
  it("opens lit on the row equal to the value and lights one row as the pointer moves", () => {
    render(<Field suggestions={["JetPack 7.1", "JetPack 7.1.1"]} start="JetPack 7.1" />);
    fireEvent.click(input());
    const lit = () => [...document.querySelectorAll(".srx-suggest__item--on")].map((o) => o.textContent);
    expect(lit()).toEqual(["JetPack 7.1"]);
    fireEvent.mouseEnter(screen.getByText("JetPack 7.1.1", { selector: "[role=option]" }));
    expect(lit()).toEqual(["JetPack 7.1.1"]);
    const chosen = screen.getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true");
    expect(chosen.map((o) => o.textContent)).toEqual(["JetPack 7.1"]);
  });
});
