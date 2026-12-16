import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { LaunchItemView } from "./localShell";
import { NewSessionDialog, resetNewSessionMemory } from "./NewSessionDialog";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  resetNewSessionMemory();
});

afterEach(cleanup);

const PWSH: LaunchItemView = { id: "pwsh", label: "Local pwsh" };
const CMD: LaunchItemView = { id: "cmd", label: "Local cmd" };
const WSL: LaunchItemView = { id: "wsl:ubuntu", label: "WSL (Ubuntu)" };

function setup(over: { items?: readonly LaunchItemView[]; open?: (id: string) => Promise<void> } = {}) {
  const onPick = vi.fn();
  const onClose = vi.fn();
  const onOpenLocal = vi.fn(over.open ?? (() => Promise.resolve()));
  render(
    <NewSessionDialog
      localItems={over.items ?? [PWSH, CMD, WSL]}
      onPick={onPick}
      onOpenLocal={onOpenLocal}
      onClose={onClose}
    />,
  );
  return { onPick, onClose, onOpenLocal };
}

describe("NewSessionDialog opened on the local list", () => {
  const mount = (items: readonly LaunchItemView[]) =>
    render(
      <NewSessionDialog
        localItems={items}
        startWithLocal
        onPick={vi.fn()}
        onOpenLocal={() => Promise.resolve()}
        onClose={vi.fn()}
      />,
    );

  it("shows the shells at once and puts the focus on the first one", () => {
    mount([PWSH, CMD, WSL]);
    const list = screen.getByRole("list", { name: "Shells on this computer" });
    expect(within(list).getAllByRole("button")).toHaveLength(3);
    expect(document.activeElement).toBe(within(list).getAllByRole("button")[0]);
  });

  it("stays on the three cards when this computer has no shell", () => {
    mount([]);
    expect(screen.queryByRole("list", { name: "Shells on this computer" })).toBeNull();
  });
});

const card = (name: RegExp) => screen.getByRole("button", { name });
const key = (k: string, mods: Partial<KeyboardEventInit> = {}) =>
  fireEvent.keyDown(document.activeElement as HTMLElement, { key: k, ...mods });
const shells = () => screen.getByRole("list", { name: "Shells on this computer" });

describe("NewSessionDialog (DESIGN.md 3.1.17, AC-84, AC-85)", () => {
  it("is a modal dialog titled New session, with a close button", () => {
    setup();

    const dialog = screen.getByRole("dialog", { name: "New session" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
  });

  it("offers three cards, each with icon, name and a line", () => {
    setup();

    const cards = [card(/^Serial/), card(/^SSH/), card(/^Local terminal/)];
    expect(cards.map((c) => c.querySelector("[data-icon]")?.getAttribute("data-icon"))).toEqual([
      "serial",
      "ssh",
      "terminal",
    ]);
    expect(cards[0]?.textContent).toContain("COM ports, USB serial adapters, Bluetooth serial");
    expect(cards[1]?.textContent).toContain("user@host, password or private key");
    expect(cards[2]?.textContent).toContain("PowerShell, cmd, WSL, bash");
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

  it("moves between the three cards with Left and Right, wrapping round", () => {
    setup();

    key("ArrowRight");
    expect(document.activeElement).toBe(card(/^SSH/));
    key("ArrowRight");
    expect(document.activeElement).toBe(card(/^Local terminal/));
    key("ArrowRight");
    expect(document.activeElement).toBe(card(/^Serial/));
    key("ArrowLeft");
    expect(document.activeElement).toBe(card(/^Local terminal/));
  });

  it("picks serial and SSH by click, which is what Enter and Space do on a button", () => {
    const { onPick } = setup();

    fireEvent.click(card(/^SSH/));
    fireEvent.click(card(/^Serial/));

    expect(onPick.mock.calls).toEqual([["ssh"], ["serial"]]);
  });

  it("picks with the digits 1 and 2, opens the shell list with 3, and ignores the others and modified ones", () => {
    const { onPick } = setup();

    key("2");
    key("1");
    key("4");
    key("1", { ctrlKey: true });
    expect(onPick.mock.calls).toEqual([["ssh"], ["serial"]]);

    key("3");
    expect(shells()).toBeTruthy();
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

describe("NewSessionDialog local terminal (v0.2.5, AC-84, AC-145)", () => {
  it("shows no shell list until the local card is chosen", () => {
    setup();
    expect(screen.queryByRole("list", { name: "Shells on this computer" })).toBeNull();
  });

  it("lists the shells when the card is chosen, and picks nothing yet", () => {
    const { onPick, onOpenLocal } = setup();

    fireEvent.click(card(/^Local terminal/));

    const names = within(shells())
      .getAllByRole("button")
      .map((b) => b.textContent);
    expect(names).toEqual(["Local pwsh", "Local cmd", "WSL (Ubuntu)"]);
    expect(onPick).not.toHaveBeenCalled();
    expect(onOpenLocal).not.toHaveBeenCalled();
  });

  it("puts the focus on the first shell, so Enter opens it", () => {
    setup();

    fireEvent.click(card(/^Local terminal/));

    expect(document.activeElement).toBe(within(shells()).getByRole("button", { name: "Local pwsh" }));
  });

  it("moves between the shells with Up and Down", () => {
    setup();
    fireEvent.click(card(/^Local terminal/));

    key("ArrowDown");
    expect(document.activeElement).toBe(within(shells()).getByRole("button", { name: "Local cmd" }));
    key("ArrowDown");
    key("ArrowDown");
    expect(document.activeElement).toBe(within(shells()).getByRole("button", { name: "Local pwsh" }));
    key("ArrowUp");
    expect(document.activeElement).toBe(within(shells()).getByRole("button", { name: "WSL (Ubuntu)" }));
  });

  it("opens the shell that is picked, by its id", async () => {
    const { onOpenLocal } = setup();
    fireEvent.click(card(/^Local terminal/));

    fireEvent.click(within(shells()).getByRole("button", { name: "WSL (Ubuntu)" }));

    await waitFor(() => expect(onOpenLocal).toHaveBeenCalledWith("wsl:ubuntu"));
    expect(onOpenLocal).toHaveBeenCalledTimes(1);
  });

  it("opens one shell once however often it is clicked while it starts", async () => {
    let finish: () => void = () => {};
    const { onOpenLocal } = setup({ open: () => new Promise<void>((r) => (finish = r)) });
    fireEvent.click(card(/^Local terminal/));
    const first = within(shells()).getByRole("button", { name: "Local pwsh" });

    fireEvent.click(first);
    fireEvent.click(first);
    fireEvent.click(within(shells()).getByRole("button", { name: "Local cmd" }));

    expect(onOpenLocal).toHaveBeenCalledTimes(1);
    await act(async () => finish());
  });

  it("starts on the local card next time, once a shell was chosen there", async () => {
    setup();
    fireEvent.click(card(/^Local terminal/));
    fireEvent.click(within(shells()).getByRole("button", { name: "Local pwsh" }));
    await waitFor(() => undefined);
    cleanup();

    setup();

    expect(document.activeElement).toBe(card(/^Local terminal/));
  });

  it("says why in the person's language when the shell would not start, and lets another be tried", async () => {
    const { onOpenLocal } = setup({
      open: (id) => (id === "pwsh" ? Promise.reject({ kind: "spawnFailed", message: "cannot start" }) : Promise.resolve()),
    });
    fireEvent.click(card(/^Local terminal/));

    fireEvent.click(within(shells()).getByRole("button", { name: "Local pwsh" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("Could not start the shell. It may have been moved or removed.");
    expect(alert.textContent).not.toContain("cannot start");
    fireEvent.click(within(shells()).getByRole("button", { name: "Local cmd" }));
    await waitFor(() => expect(onOpenLocal).toHaveBeenCalledWith("cmd"));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("closes on Escape from the shell list too", () => {
    const { onClose } = setup();
    fireEvent.click(card(/^Local terminal/));

    key("Escape");

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("takes the shell names as text, never as markup", () => {
    setup({ items: [{ id: "x", label: "<img src=x onerror=alert(1)>" }] });
    fireEvent.click(card(/^Local terminal/));

    expect(shells().querySelector("img")).toBeNull();
    expect(within(shells()).getByRole("button").textContent).toBe("<img src=x onerror=alert(1)>");
  });
});

describe("NewSessionDialog without any shell", () => {
  it("disables the local card and says why", () => {
    setup({ items: [] });

    const local = card(/^Local terminal/) as HTMLButtonElement;
    expect(local.disabled).toBe(true);
    expect(local.textContent).toContain("No shell was found on this computer");
  });

  it("does not open the list with 3, and Left and Right skip the disabled card", () => {
    setup({ items: [] });

    key("3");
    expect(screen.queryByRole("list", { name: "Shells on this computer" })).toBeNull();
    key("ArrowRight");
    expect(document.activeElement).toBe(card(/^SSH/));
    key("ArrowRight");
    expect(document.activeElement).toBe(card(/^Serial/));
    key("ArrowLeft");
    expect(document.activeElement).toBe(card(/^SSH/));
  });

  it("starts on Serial even when the local card was used last", () => {
    const first = setup();
    fireEvent.click(card(/^Local terminal/));
    fireEvent.click(within(shells()).getByRole("button", { name: "Local pwsh" }));
    expect(first.onOpenLocal).toHaveBeenCalled();
    cleanup();

    setup({ items: [] });

    expect(document.activeElement).toBe(card(/^Serial/));
  });
});
