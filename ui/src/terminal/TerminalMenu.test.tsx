import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TerminalMenu } from "./TerminalMenu";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

function setup(canCopy = true) {
  const onAction = vi.fn();
  const onClose = vi.fn();
  render(<TerminalMenu x={10} y={10} canCopy={canCopy} onAction={onAction} onClose={onClose} />);
  return { onAction, onClose };
}

const item = (name: string) => screen.getByRole("menuitem", { name: new RegExp(`^${name}`) });

describe("TerminalMenu (DESIGN.md 3.1.10)", () => {
  it("offers copy, paste, select all, clear screen and find, in that order", () => {
    setup();

    const names = screen.getAllByRole("menuitem").map((b) => b.querySelector(".srx-tmenu__label")?.textContent);
    expect(names).toEqual(["Copy", "Paste", "Select all", "Clear screen", "Find…"]);
  });

  it("divides the text actions from the screen actions", () => {
    setup();

    const order = [...screen.getByRole("menu").children].map((el) => el.getAttribute("role"));
    expect(order).toEqual(["menuitem", "menuitem", "menuitem", "separator", "menuitem", "menuitem"]);
  });

  it("draws each item with its icon", () => {
    setup();

    const icons = screen.getAllByRole("menuitem").map((b) => b.querySelector("[data-icon]")?.getAttribute("data-icon"));
    expect(icons).toEqual(["copy", "paste", "selectAll", "clearScreen", "search"]);
  });

  it("runs the item that is clicked", () => {
    const { onAction } = setup();

    fireEvent.click(item("Paste"));

    expect(onAction).toHaveBeenCalledWith("paste");
  });

  it("cannot copy when nothing is selected, and starts on the first item that works", () => {
    const { onAction } = setup(false);

    expect((item("Copy") as HTMLButtonElement).disabled).toBe(true);
    expect(document.activeElement).toBe(item("Paste"));
    fireEvent.click(item("Copy"));
    expect(onAction).not.toHaveBeenCalled();
  });

  it("starts on Copy when text is selected", () => {
    setup(true);

    expect(document.activeElement).toBe(item("Copy"));
  });

  it("moves with the arrow keys, skipping what cannot be used and wrapping around", () => {
    setup(false);
    const menu = screen.getByRole("menu");

    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(item("Find"));
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(item("Paste"));
  });

  it("closes on Escape, on Tab and on a click outside it", () => {
    const { onClose } = setup();
    const menu = screen.getByRole("menu");

    fireEvent.keyDown(menu, { key: "Escape" });
    fireEvent.keyDown(menu, { key: "Tab" });
    fireEvent.mouseDown(document.body);

    expect(onClose).toHaveBeenCalledTimes(3);
  });

  it("does not close on a click inside it", () => {
    const { onClose } = setup();

    fireEvent.mouseDown(item("Paste"));

    expect(onClose).not.toHaveBeenCalled();
  });

  it("shows the keys of the items that have them", () => {
    setup();

    expect(item("Copy").textContent).toContain("Ctrl+Shift+C");
    expect(item("Paste").getAttribute("aria-keyshortcuts")).toBe("Control+V");
    expect(item("Select all").getAttribute("aria-keyshortcuts")).toBeNull();
  });
});
