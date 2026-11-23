import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Binding } from "../keys/api";
import { Shortcuts } from "./Shortcuts";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const bind = (
  command: string,
  keys: string,
  when: Binding["when"] = "focus:app",
  defaultKeys = keys,
): Binding => ({ command, keys, when, defaultKeys });

const BINDINGS: Binding[] = [
  bind("terminal.next_tab", "Ctrl+Tab"),
  bind("session.new", "Ctrl+T"),
  bind("terminal.close_tab", "Ctrl+W", "focus:terminal"),
  bind("device.toggle_sidebar", "Ctrl+["),
  bind("settings.open", "Ctrl+,"),
  bind("palette.open", "Ctrl+K"),
];

const setup = (over: Partial<Parameters<typeof Shortcuts>[0]> = {}) => {
  const props = {
    bindings: BINDINGS,
    problem: null as string | null,
    available: new Set(["terminal.next_tab", "session.new", "terminal.close_tab", "settings.open"]),
    save: vi.fn<(command: string, keys: string) => Promise<void>>(async () => {}),
    reset: vi.fn(async () => {}),
    pause: vi.fn(),
    ...over,
  };
  render(<Shortcuts {...props} />);
  return props;
};

const row = (name: string) =>
  screen
    .getAllByRole("row")
    .find((r) => within(r).queryAllByRole("cell")[0]?.textContent === name) as HTMLElement;
const edit = (name: string) => fireEvent.click(within(row(name)).getByRole("button", { name: /Change/ }));
const field = () => screen.getByRole("textbox", { name: /Press the new keys/ });
const record = (init: KeyboardEventInit & { key: string }) => fireEvent.keyDown(field(), init);
const saveButton = () => screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;

describe("Shortcuts list", () => {
  it("lists the six commands in the order of the design", () => {
    setup();

    const rows = screen.getAllByRole("row").slice(1);

    expect(rows.map((r) => within(r).getAllByRole("cell")[0]?.textContent)).toEqual([
      "Next tab",
      "New session",
      "Close tab",
      "Device bar",
      "Settings",
      "Command palette",
    ]);
  });

  it("shows each command's keys and where they apply", () => {
    setup();

    expect(within(row("Close tab")).getByText("Ctrl+W")).toBeTruthy();
    expect(within(row("Close tab")).getByText("Terminal")).toBeTruthy();
    expect(within(row("New session")).getByText("Everywhere")).toBeTruthy();
  });

  it("says a command is not available yet, and does not let its keys be changed", () => {
    setup();

    expect(within(row("Device bar")).getByText("Not available yet")).toBeTruthy();
    expect(within(row("Command palette")).getByText("Not available yet")).toBeTruthy();
    expect(within(row("Device bar")).queryByRole("button", { name: /Change/ })).toBeNull();
    expect(within(row("New session")).queryByText("Not available yet")).toBeNull();
  });

  it("shows why the file was not used, when it was not", () => {
    setup({ problem: "keymap.toml: broken" });

    expect(screen.getByRole("alert").textContent).toContain("keymap.toml: broken");
  });

  it("shows no notice when the file was fine", () => {
    setup();

    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("does not offer to import VS Code keys, which v0.1 does not have", () => {
    setup();

    expect(screen.queryByText(/VS Code/i)).toBeNull();
  });
});

describe("Shortcuts recording (RL-27)", () => {
  it("pauses the shortcuts while it listens, and resumes when it is cancelled", () => {
    const p = setup();

    edit("New session");
    expect(p.pause).toHaveBeenLastCalledWith(true);
    fireEvent.keyDown(field(), { key: "Escape" });

    expect(p.pause).toHaveBeenLastCalledWith(false);
    expect(screen.queryByRole("textbox", { name: /Press the new keys/ })).toBeNull();
  });

  it("resumes the shortcuts if the panel goes away while it listens", () => {
    const p = setup();
    edit("New session");

    cleanup();

    expect(p.pause).toHaveBeenLastCalledWith(false);
  });

  it("shows what was pressed and saves it", async () => {
    const p = setup();
    edit("New session");

    record({ key: "n", ctrlKey: true, shiftKey: true });
    expect(field().getAttribute("value")).toBe("Ctrl+Shift+N");
    fireEvent.click(saveButton());

    await waitFor(() => expect(p.save).toHaveBeenCalledWith("session.new", "Ctrl+Shift+N"));
    await waitFor(() => expect(screen.queryByRole("textbox", { name: /Press the new keys/ })).toBeNull());
    expect(p.pause).toHaveBeenLastCalledWith(false);
  });

  it("does not take a modifier on its own as the keys", () => {
    setup();
    edit("New session");

    record({ key: "Control", ctrlKey: true });

    expect(saveButton().disabled).toBe(true);
    expect(field().getAttribute("value")).toBe("");
  });

  it("refuses keys that would take ordinary typing, and does not allow saving", () => {
    const p = setup();
    edit("New session");

    record({ key: "n" });

    expect(screen.getByText("Use Ctrl, Alt or Meta with the key, or an F1 to F12 key.")).toBeTruthy();
    expect(saveButton().disabled).toBe(true);
    expect(p.save).not.toHaveBeenCalled();
  });

  it("accepts a function key on its own", () => {
    setup();
    edit("New session");

    record({ key: "F5" });

    expect(saveButton().disabled).toBe(false);
  });

  it("shows a conflict at once in red, names the other command, and does not allow saving", () => {
    const p = setup();
    edit("New session");

    record({ key: "k", ctrlKey: true });

    const message = screen.getByText("Ctrl+K is already used by Command palette.");
    expect(message.closest("[role='alert']")).not.toBeNull();
    expect(saveButton().disabled).toBe(true);
    fireEvent.click(saveButton());
    expect(p.save).not.toHaveBeenCalled();
  });

  it("clears the conflict when another key is pressed", () => {
    setup();
    edit("New session");
    record({ key: "k", ctrlKey: true });

    record({ key: "n", ctrlKey: true });

    expect(screen.queryByText(/already used by/)).toBeNull();
    expect(saveButton().disabled).toBe(false);
  });

  it("allows the same key in another scope (Ctrl+W is the terminal's, Ctrl+T the app's)", () => {
    setup();
    edit("New session");

    // Ctrl+W is bound in the terminal scope only; the app scope is free to use it.
    record({ key: "w", ctrlKey: true });

    expect(screen.queryByText(/already used by/)).toBeNull();
    expect(saveButton().disabled).toBe(false);
  });

  it("lets a terminal command take a key an app command has, as the design allows", () => {
    setup();
    edit("Close tab");

    // Conflicts are per scope (DESIGN.md 4.19). Inside the terminal this key now
    // closes the tab; elsewhere it still opens a new session.
    record({ key: "t", ctrlKey: true });

    expect(screen.queryByText(/already used by/)).toBeNull();
    expect(saveButton().disabled).toBe(false);
  });

  it("does not call its own current keys a conflict", () => {
    setup();
    edit("New session");

    record({ key: "t", ctrlKey: true });

    expect(screen.queryByText(/already used by/)).toBeNull();
  });

  it("keeps the recording open and says why when the backend refuses", async () => {
    const save = vi.fn(async () => Promise.reject(new Error("keymap: refused by the backend")));
    setup({ save });
    edit("New session");
    record({ key: "n", ctrlKey: true });

    fireEvent.click(saveButton());

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("refused by the backend"));
    expect(field()).toBeTruthy();
  });

  it("moves from one command to another without leaving the first one recording", () => {
    setup();
    edit("New session");

    edit("Settings");
    record({ key: "n", ctrlKey: true });
    fireEvent.click(saveButton());

    expect(screen.getAllByRole("textbox", { name: /Press the new keys/ })).toHaveLength(1);
  });
});

const CHANGED = BINDINGS.map((b) => (b.command === "session.new" ? { ...b, keys: "Ctrl+N" } : b));

describe("Shortcuts reset", () => {
  it("is off while every key is the default, since there is nothing to restore", () => {
    setup();

    expect((screen.getByRole("button", { name: "Restore defaults" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("restores the defaults", async () => {
    const p = setup({ bindings: CHANGED });

    fireEvent.click(screen.getByRole("button", { name: "Restore defaults" }));

    await waitFor(() => expect(p.reset).toHaveBeenCalledTimes(1));
  });

  it("says why when the reset could not be saved", async () => {
    const reset = vi.fn(async () => Promise.reject(new Error("could not read or save the key bindings")));
    setup({ reset, bindings: CHANGED });

    fireEvent.click(screen.getByRole("button", { name: "Restore defaults" }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not read or save"));
  });

  it("shows a changed key with the default beside it", () => {
    setup({ bindings: BINDINGS.map((b) => (b.command === "session.new" ? { ...b, keys: "Ctrl+N" } : b)) });

    expect(within(row("New session")).getByText("Ctrl+N")).toBeTruthy();
    expect(within(row("New session")).getByText("Default: Ctrl+T")).toBeTruthy();
  });

  it("shows no default note for a key that is still the default", () => {
    setup();

    expect(within(row("New session")).queryByText(/Default:/)).toBeNull();
  });
});

describe("Shortcuts gaps found by mutation", () => {
  it("does not blame the command being changed for a clash between two others", () => {
    // Two other commands already share a key (the file was edited by hand and the
    // backend would have fallen back, but the list may still be shown). Changing a
    // third command to a free key must not be blocked by it.
    const clashing = BINDINGS.map((b) => (b.command === "settings.open" ? { ...b, keys: "Ctrl+K" } : b));
    setup({ bindings: clashing });
    edit("New session");

    record({ key: "n", ctrlKey: true });

    expect(screen.queryByText(/already used by/)).toBeNull();
    expect(saveButton().disabled).toBe(false);
  });

  it("leaves only the recording on Escape, so the window around it stays open", () => {
    const outer = vi.fn();
    const p = setup();
    edit("New session");
    document.addEventListener("keydown", outer);

    fireEvent.keyDown(field(), { key: "Escape" });
    document.removeEventListener("keydown", outer);

    expect(outer).not.toHaveBeenCalled();
    expect(p.pause).toHaveBeenLastCalledWith(false);
  });

  it("clears an earlier failure as soon as other keys are pressed", async () => {
    const save = vi.fn(async () => Promise.reject(new Error("keymap: refused by the backend")));
    setup({ save });
    edit("New session");
    record({ key: "n", ctrlKey: true });
    fireEvent.click(saveButton());
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("refused by the backend"));

    record({ key: "m", ctrlKey: true });

    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("Shortcuts for the AI commands (T65, RL-27)", () => {
  const AI_BINDINGS: Binding[] = [
    bind("session.new", "Ctrl+T"),
    bind("terminal.close_tab", "Ctrl+W", "focus:terminal"),
    bind("ai.toggle_sidebar", "Ctrl+]"),
    bind("ai.ask_on_selection", "Ctrl+I", "focus:terminal"),
    bind("ai.send_to_chat", "Ctrl+L", "focus:terminal"),
    bind("ai.stop", "Escape", "focus:ai"),
    bind("palette.open", "Ctrl+K"),
  ];
  const withAi = (over: Partial<Parameters<typeof Shortcuts>[0]> = {}) =>
    setup({
      bindings: AI_BINDINGS,
      available: new Set(AI_BINDINGS.map((b) => b.command)),
      ...over,
    });

  it("lists the four AI commands with their keys and where they apply", () => {
    withAi();

    expect(within(row("AI sidebar")).getByText("Ctrl+]")).toBeTruthy();
    expect(within(row("AI sidebar")).getByText("Everywhere")).toBeTruthy();
    expect(within(row("Ask AI about selection")).getByText("Ctrl+I")).toBeTruthy();
    expect(within(row("Ask AI about selection")).getByText("Terminal")).toBeTruthy();
    expect(within(row("Send selection to chat")).getByText("Ctrl+L")).toBeTruthy();
    expect(within(row("Send selection to chat")).getByText("Terminal and AI input")).toBeTruthy();
    expect(within(row("Stop AI reply")).getByText("Escape")).toBeTruthy();
    expect(within(row("Stop AI reply")).getByText("AI panel")).toBeTruthy();
  });

  it("changes the key of an AI command and saves it", async () => {
    const props = withAi();
    edit("Send selection to chat");

    record({ key: "j", ctrlKey: true, shiftKey: true });
    fireEvent.click(saveButton());

    await waitFor(() => expect(props.save).toHaveBeenCalledWith("ai.send_to_chat", "Ctrl+Shift+J"));
  });

  it("refuses a key that another AI command in the same scope has, and names it", () => {
    withAi();
    edit("Send selection to chat");

    record({ key: "i", ctrlKey: true });

    expect(screen.getByRole("alert").textContent).toContain("Ask AI about selection");
    expect(saveButton().disabled).toBe(true);
  });

  it("allows the AI panel's stop to take a key an app command has", () => {
    withAi();
    edit("Stop AI reply");

    record({ key: "k", ctrlKey: true });

    expect(screen.queryByRole("alert")).toBeNull();
    expect(saveButton().disabled).toBe(false);
  });

  it("refuses a bare letter for the stop key, like for any other command", () => {
    withAi();
    edit("Stop AI reply");

    record({ key: "q" });

    expect(saveButton().disabled).toBe(true);
  });
});
