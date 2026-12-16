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

const box = () => screen.getByTestId("paste-edit") as HTMLTextAreaElement;

describe("PasteGuard", () => {
  it("shows how many lines will be sent", () => {
    render(<PasteGuard text={"one\ntwo\nthree"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(screen.getByText(/3 lines/)).toBeTruthy();
  });

  it("puts the pasted text in a box the person can edit", () => {
    render(<PasteGuard text={"first line\nsecond"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(box().value).toBe("first line\nsecond");
    expect(box().readOnly).toBe(false);
  });

  it("keeps the whole text, however long, so nothing is cut behind the person's back", () => {
    const text = `${"x".repeat(5000)}\nend`;
    render(<PasteGuard text={text} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(box().value).toBe(text);
  });

  it("counts the lines again as the text is edited", () => {
    render(<PasteGuard text={"a\nb\nc"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    fireEvent.change(box(), { target: { value: "a\nb" } });

    expect(screen.getByText(/2 lines/)).toBeTruthy();
  });

  it("shows markup as text, never as markup", () => {
    render(<PasteGuard text={"<img src=x onerror=alert(1)>\nb"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(box().value).toContain("<img");
    expect(document.querySelector("img")).toBeNull();
  });

  it("shows control characters as pictures so none is hidden in the box", () => {
    render(<PasteGuard text={"a\u0003b\nc"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    expect(box().value).toContain("␃");
    expect(box().value).not.toContain("\u0003");
  });

  it("sends the real control character back when the text was edited around it", () => {
    const onConfirm = vi.fn();
    render(<PasteGuard text={"a\u0003b\nc"} onConfirm={onConfirm} onCancel={vi.fn()} />);

    fireEvent.change(box(), { target: { value: "a␃b\nedited" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(onConfirm).toHaveBeenCalledWith("a\u0003b\nedited");
  });

  it("sends the text as it was left, not as it was pasted", () => {
    const onConfirm = vi.fn();
    render(<PasteGuard text={"a\nb"} onConfirm={onConfirm} onCancel={vi.fn()} />);
    expect(onConfirm).not.toHaveBeenCalled();

    fireEvent.change(box(), { target: { value: "a\nedited" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledWith("a\nedited");
  });

  it("sends the pasted text unchanged when it was not edited", () => {
    const onConfirm = vi.fn();
    render(<PasteGuard text={"a\nb"} onConfirm={onConfirm} onCancel={vi.fn()} />);

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(onConfirm).toHaveBeenCalledWith("a\nb");
  });

  it("cannot send an emptied box", () => {
    render(<PasteGuard text={"a\nb"} onConfirm={vi.fn()} onCancel={vi.fn()} />);

    fireEvent.change(box(), { target: { value: "" } });

    expect((screen.getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled).toBe(true);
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
