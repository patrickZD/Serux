import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { SearchBar } from "./SearchBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

const lines = ["boot ok", "Error: timeout", "retry error 2"];

function type(text: string) {
  fireEvent.change(screen.getByLabelText("Find"), { target: { value: text } });
}

describe("SearchBar", () => {
  it("shows how many matches there are and which one is current", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    type("error");

    expect(screen.getByText("1 / 2")).toBeTruthy();
  });

  it("reveals the first match as soon as there is one", () => {
    const onReveal = vi.fn();
    render(<SearchBar lines={lines} onReveal={onReveal} onClose={vi.fn()} />);

    type("error");

    expect(onReveal).toHaveBeenLastCalledWith({ line: 1, start: 0, end: 5 });
  });

  it("goes to the next match and wraps", () => {
    const onReveal = vi.fn();
    render(<SearchBar lines={lines} onReveal={onReveal} onClose={vi.fn()} />);
    type("error");

    fireEvent.click(screen.getByRole("button", { name: "Next match" }));
    expect(onReveal).toHaveBeenLastCalledWith({ line: 2, start: 6, end: 11 });
    expect(screen.getByText("2 / 2")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Next match" }));
    expect(screen.getByText("1 / 2")).toBeTruthy();
  });

  it("goes to the previous match and wraps", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");

    fireEvent.click(screen.getByRole("button", { name: "Previous match" }));

    expect(screen.getByText("2 / 2")).toBeTruthy();
  });

  it("says so when nothing matches", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    type("zzz");

    expect(screen.getByText("No matches")).toBeTruthy();
  });

  it("uses the query as a pattern only when regex is on", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    type("e.ror");
    expect(screen.getByText("No matches")).toBeTruthy();

    fireEvent.click(screen.getByLabelText("Regular expression"));
    expect(screen.getByText("1 / 2")).toBeTruthy();
  });

  it("explains a broken pattern and keeps working", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    fireEvent.click(screen.getByLabelText("Regular expression"));

    type("(");

    expect(screen.getByRole("alert").textContent).toContain("Invalid");
    type("error");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("closes on Escape", () => {
    const onClose = vi.fn();
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={onClose} />);

    fireEvent.keyDown(screen.getByLabelText("Find"), { key: "Escape" });

    expect(onClose).toHaveBeenCalled();
  });

  it("moves to the next match on Enter and the previous on Shift+Enter", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");

    fireEvent.keyDown(screen.getByLabelText("Find"), { key: "Enter" });
    expect(screen.getByText("2 / 2")).toBeTruthy();

    fireEvent.keyDown(screen.getByLabelText("Find"), { key: "Enter", shiftKey: true });
    expect(screen.getByText("1 / 2")).toBeTruthy();
  });

  it("starts with the field focused", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    expect(document.activeElement).toBe(screen.getByLabelText("Find"));
  });
});
