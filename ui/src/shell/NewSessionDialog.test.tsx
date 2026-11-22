import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { NewSessionDialog, resetNewSessionMemory } from "./NewSessionDialog";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  resetNewSessionMemory();
});

afterEach(cleanup);

function setup() {
  const onPick = vi.fn();
  const onClose = vi.fn();
  render(<NewSessionDialog onPick={onPick} onClose={onClose} />);
  return { onPick, onClose };
}

const card = (name: RegExp) => screen.getByRole("button", { name });

describe("NewSessionDialog (DESIGN.md 3.1.17, AC-84, AC-85)", () => {
  it("is a modal dialog titled New session, with a close button", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "New session" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
  });

  it("offers two cards, each with icon, name and a line, and no local terminal", () => {
    setup();

    const cards = [card(/^Serial/), card(/^SSH/)];
    expect(cards.map((c) => c.querySelector("[data-icon]")?.getAttribute("data-icon"))).toEqual(["serial", "ssh"]);
    expect(cards[0]?.textContent).toContain("COM ports, USB serial adapters, Bluetooth serial");
    expect(cards[1]?.textContent).toContain("user@host, password or private key");
    expect(screen.queryByText(/local|PowerShell/i)).toBeNull();
  });

  it("starts on Serial the first time", () => {
    setup();

    expect(document.activeElement).toBe(card(/^Serial/));
  });

  it("starts on the card picked last time, for as long as the window lives", () => {
    const first = setup();
    fireEvent.click(card(/^SSH/));
    expect(first.onPick).toHaveBeenCalledWith("ssh");
    cleanup();

    setup();

    expect(document.activeElement).toBe(card(/^SSH/));
  });

  it("moves between the cards with Left and Right, wrapping round", () => {
    setup();

    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "ArrowRight" });
    expect(document.activeElement).toBe(card(/^SSH/));
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "ArrowRight" });
    expect(document.activeElement).toBe(card(/^Serial/));
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "ArrowLeft" });
    expect(document.activeElement).toBe(card(/^SSH/));
  });

  it("picks the focused card by click, which is what Enter and Space do on a button", () => {
    const { onPick } = setup();

    fireEvent.click(card(/^SSH/));
    fireEvent.click(card(/^Serial/));

    expect(onPick.mock.calls).toEqual([["ssh"], ["serial"]]);
  });

  it("picks with the digits 1 and 2, and ignores the others and modified ones", () => {
    const { onPick } = setup();

    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "2" });
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "1" });
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "3" });
    fireEvent.keyDown(document.activeElement as HTMLElement, { key: "1", ctrlKey: true });

    expect(onPick.mock.calls).toEqual([["ssh"], ["serial"]]);
  });

  it("closes on Escape and on the close button, and not on the backdrop", () => {
    const { onPick, onClose } = setup();

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(2);

    fireEvent.mouseDown(document.body);
    fireEvent.click(screen.getByRole("dialog").parentElement as HTMLElement);
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(onPick).not.toHaveBeenCalled();
  });
});
