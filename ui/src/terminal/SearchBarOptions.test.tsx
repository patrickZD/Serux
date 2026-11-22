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
const words = ["foo bar", "foobar", "bar"];

const field = () => screen.getByLabelText("Find");
const caseBtn = () => screen.getByRole("button", { name: "Match case" });
const wordBtn = () => screen.getByRole("button", { name: "Whole word" });
const regexBtn = () => screen.getByRole("button", { name: "Regular expression" });

function type(text: string) {
  fireEvent.change(field(), { target: { value: text } });
}

describe("SearchBar options (DESIGN.md 3.1.10)", () => {
  it("has three toggles for case, whole word and regular expression, all off at first", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    for (const b of [caseBtn(), wordBtn(), regexBtn()]) {
      expect(b.getAttribute("aria-pressed")).toBe("false");
    }
    expect([caseBtn().textContent, wordBtn().textContent, regexBtn().textContent]).toEqual(["Aa", "ab", ".*"]);
  });

  it("names the shortcut in each tooltip", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    expect(caseBtn().getAttribute("title")).toContain("Alt+C");
    expect(wordBtn().getAttribute("title")).toContain("Alt+W");
    expect(regexBtn().getAttribute("title")).toContain("Alt+R");
    expect(screen.getByRole("button", { name: "Next match" }).getAttribute("title")).toContain("Enter");
    expect(screen.getByRole("button", { name: "Previous match" }).getAttribute("title")).toContain("Shift+Enter");
  });

  it("matches case exactly when Aa is on", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");
    expect(screen.getByText("1/2")).toBeTruthy();

    fireEvent.click(caseBtn());

    expect(caseBtn().getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("1/1")).toBeTruthy();
  });

  it("matches whole words only when ab is on", () => {
    render(<SearchBar lines={words} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("bar");
    expect(screen.getByText("1/3")).toBeTruthy();

    fireEvent.click(wordBtn());

    expect(screen.getByText("1/2")).toBeTruthy();
  });

  it("toggles with Alt+C, Alt+W and Alt+R, from the field", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    fireEvent.keyDown(field(), { key: "c", altKey: true });
    fireEvent.keyDown(field(), { key: "w", altKey: true });
    fireEvent.keyDown(field(), { key: "r", altKey: true });

    for (const b of [caseBtn(), wordBtn(), regexBtn()]) {
      expect(b.getAttribute("aria-pressed")).toBe("true");
    }
    fireEvent.keyDown(field(), { key: "C", altKey: true });
    expect(caseBtn().getAttribute("aria-pressed")).toBe("false");
  });

  it("toggles with the keys while a toggle has the focus", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    fireEvent.keyDown(regexBtn(), { key: "w", altKey: true });

    expect(wordBtn().getAttribute("aria-pressed")).toBe("true");
  });

  it("ignores plain letters and Ctrl+Alt, which are not ours", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    fireEvent.keyDown(field(), { key: "c" });
    fireEvent.keyDown(field(), { key: "c", altKey: true, ctrlKey: true });

    expect(caseBtn().getAttribute("aria-pressed")).toBe("false");
  });
});

describe("SearchBar stepping", () => {
  it("steps forward on F3 and back on Shift+F3", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");

    fireEvent.keyDown(field(), { key: "F3" });
    expect(screen.getByText("2/2")).toBeTruthy();
    fireEvent.keyDown(field(), { key: "F3", shiftKey: true });
    expect(screen.getByText("1/2")).toBeTruthy();
  });

  it("says when the search went past the last match and started again", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");

    fireEvent.keyDown(field(), { key: "Enter" });
    expect(screen.queryByText("Wrapped to the top")).toBeNull();
    fireEvent.keyDown(field(), { key: "Enter" });

    expect(screen.getByText("1/2")).toBeTruthy();
    expect(screen.getByText("Wrapped to the top")).toBeTruthy();
  });

  it("says when a backward search went past the first match", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");

    fireEvent.keyDown(field(), { key: "Enter", shiftKey: true });

    expect(screen.getByText("2/2")).toBeTruthy();
    expect(screen.getByText("Wrapped to the bottom")).toBeTruthy();
  });

  it("drops the wrap note on the next step that does not wrap, and on a new query", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("error");
    fireEvent.keyDown(field(), { key: "Enter", shiftKey: true });
    expect(screen.getByText("Wrapped to the bottom")).toBeTruthy();

    fireEvent.keyDown(field(), { key: "Enter", shiftKey: true });
    expect(screen.queryByText("Wrapped to the bottom")).toBeNull();

    fireEvent.keyDown(field(), { key: "Enter" });
    fireEvent.keyDown(field(), { key: "Enter" });
    expect(screen.getByText("Wrapped to the top")).toBeTruthy();
    type("err");
    expect(screen.queryByText("Wrapped to the top")).toBeNull();
  });

  it("treats a single match as wrapping onto itself", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    type("boot");

    fireEvent.keyDown(field(), { key: "Enter" });

    expect(screen.getByText("Wrapped to the top")).toBeTruthy();
  });
});

describe("SearchBar when nothing matches", () => {
  it("marks the field invalid and the bar as having no results", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);

    type("zzz");

    expect(field().getAttribute("aria-invalid")).toBe("true");
    expect(screen.getByRole("search").className).toContain("srx-find--none");
    expect(screen.getByText("No matches")).toBeTruthy();
  });

  it("is not marked while the field is empty or there is a match", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("search").className).not.toContain("srx-find--none");

    type("error");

    expect(field().getAttribute("aria-invalid")).toBe("false");
    expect(screen.getByRole("search").className).not.toContain("srx-find--none");
  });

  it("does not move on Enter when there is nothing to move to", () => {
    const onReveal = vi.fn();
    render(<SearchBar lines={lines} onReveal={onReveal} onClose={vi.fn()} />);
    type("zzz");

    fireEvent.keyDown(field(), { key: "Enter" });

    expect(onReveal).not.toHaveBeenCalled();
    expect(screen.queryByText(/Wrapped/)).toBeNull();
  });
});

describe("SearchBar session record search", () => {
  const record = () => screen.getByRole("button", { name: "Search the session record" });
  const OFF = { caseSensitive: false, wholeWord: false, regex: false };

  it("hands over the text and the options the bar had", () => {
    const onSearchRecord = vi.fn();
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} onSearchRecord={onSearchRecord} />);
    fireEvent.click(caseBtn());
    fireEvent.click(wordBtn());
    type("nowhere");

    fireEvent.click(record());

    expect(onSearchRecord).toHaveBeenCalledWith("nowhere", { ...OFF, caseSensitive: true, wholeWord: true });
  });

  it("is offered while the regular expression option is on, and hands the option over", () => {
    const onSearchRecord = vi.fn();
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} onSearchRecord={onSearchRecord} />);
    fireEvent.click(regexBtn());

    type("no+where");
    fireEvent.click(record());

    expect(onSearchRecord).toHaveBeenCalledWith("no+where", { ...OFF, regex: true });
  });

  it("is not offered for a pattern that does not compile", () => {
    render(<SearchBar lines={lines} onReveal={vi.fn()} onClose={vi.fn()} onSearchRecord={vi.fn()} />);
    fireEvent.click(regexBtn());

    type("(");

    expect(screen.queryByRole("button", { name: "Search the session record" })).toBeNull();
  });
});
