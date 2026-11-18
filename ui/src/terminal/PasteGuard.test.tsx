import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { PasteGuard, needsConfirmation } from "./PasteGuard";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

describe("needsConfirmation", () => {
  it.each([
    ["", false],
    ["ls", false],
    ["ls -l\n", false], // one line with its ending is a normal paste
    ["ls -l\r\n", false],
    ["a\nb", true],
    ["a\r\nb", true],
    ["a\rb", true],
    ["a\n\n", true], // a second empty line still sends a second Enter
    ["\n", false],
  ])("%j -> %s", (text, expected) => {
    expect(needsConfirmation(text)).toBe(expected);
  });
});

describe("PasteGuard", () => {
  it("shows how many lines will be sent", () => {
    render(<PasteGuard text={"one\ntwo\nthree"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByText(/3 lines/)).toBeTruthy();
  });

  it("shows the start of the text so the user can recognise it", () => {
    render(<PasteGuard text={"first line\nsecond"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByText(/first line/)).toBeTruthy();
  });

  it("cuts a very long preview", () => {
    const text = `${"x".repeat(5000)}\nend`;
    render(<PasteGuard text={text} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    const preview = screen.getByTestId("paste-preview").textContent ?? "";
    expect(preview.length).toBeLessThan(1000);
  });

  it("shows control characters as text, never as markup", () => {
    render(<PasteGuard text={"<img src=x onerror=alert(1)>\nb"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByTestId("paste-preview").textContent).toContain("<img");
    expect(document.querySelector("img")).toBeNull();
  });

  it("sends the text only after the user confirms", () => {
    const onConfirm = vi.fn();
    render(<PasteGuard text={"a\nb"} onConfirm={onConfirm} onCancel={vi.fn()} />);
    expect(onConfirm).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("drops the text on cancel", () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(<PasteGuard text={"a\nb"} onConfirm={onConfirm} onCancel={onCancel} />);

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
  });

  it("cancels on Escape", () => {
    const onCancel = vi.fn();
    render(<PasteGuard text={"a\nb"} onConfirm={vi.fn()} onCancel={onCancel} />);

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });

    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("starts with Cancel focused so a stray Enter does not send", () => {
    render(<PasteGuard text={"a\nb"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  });
});
