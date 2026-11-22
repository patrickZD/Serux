import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { NewSessionMenu } from "./NewSessionMenu";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

function setup() {
  const anchor = document.createElement("button");
  document.body.append(anchor);
  const onPick = vi.fn();
  const onClose = vi.fn();
  render(<NewSessionMenu anchor={anchor} onPick={onPick} onClose={onClose} />);
  return { anchor, onPick, onClose };
}

describe("NewSessionMenu (DESIGN.md 3.1.17, AC-84, AC-85)", () => {
  it("offers Serial and SSH, each with its icon, and no local terminal", () => {
    setup();

    const items = screen.getAllByRole("menuitem");
    expect(items.map((b) => b.textContent)).toEqual(["Serial", "SSH"]);
    expect(items.map((b) => b.querySelector("[data-icon]")?.getAttribute("data-icon"))).toEqual(["serial", "ssh"]);
    expect(screen.getByRole("menu", { name: "New session" })).toBeTruthy();
  });

  it("starts on the first item", () => {
    setup();

    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Serial" }));
  });

  it("moves with the arrow keys and wraps round", () => {
    setup();
    const menu = screen.getByRole("menu");

    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "SSH" }));
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Serial" }));
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "SSH" }));
  });

  it("picks the focused item with Enter and the clicked item with the mouse", () => {
    const { onPick } = setup();
    const menu = screen.getByRole("menu");

    fireEvent.keyDown(menu, { key: "ArrowDown" });
    fireEvent.click(document.activeElement as HTMLElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Serial" }));

    expect(onPick.mock.calls).toEqual([["ssh"], ["serial"]]);
  });

  it("closes on Escape and on Tab without picking", () => {
    const { onPick, onClose } = setup();
    const menu = screen.getByRole("menu");

    fireEvent.keyDown(menu, { key: "Escape" });
    fireEvent.keyDown(menu, { key: "Tab" });

    expect(onClose).toHaveBeenCalledTimes(2);
    expect(onPick).not.toHaveBeenCalled();
  });

  it("closes on a press outside, but not on a press inside or on its own anchor", () => {
    const { anchor, onClose } = setup();

    fireEvent.mouseDown(screen.getByRole("menu"));
    fireEvent.mouseDown(anchor);
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.mouseDown(document.body);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("sits under the anchor, with the same left edge", () => {
    const anchor = document.createElement("button");
    anchor.getBoundingClientRect = () => ({ left: 40, bottom: 90, top: 60, right: 100, width: 60, height: 30, x: 40, y: 60, toJSON: () => ({}) });
    document.body.append(anchor);
    render(<NewSessionMenu anchor={anchor} onPick={() => {}} onClose={() => {}} />);

    const style = (screen.getByRole("menu") as HTMLElement).style;
    expect(style.left).toBe("40px");
    expect(style.top).toBe("94px");
  });
});
