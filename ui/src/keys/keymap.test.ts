import { describe, expect, it } from "vitest";

import type { Binding } from "./api";
import { chooseBinding, findConflict, keysOfEvent, normalizeKeys, type Scope } from "./keymap";

const ev = (init: KeyboardEventInit & { key: string }) => new KeyboardEvent("keydown", init);

describe("keysOfEvent", () => {
  it.each([
    [{ key: "t", ctrlKey: true }, "Ctrl+T"],
    [{ key: "T", ctrlKey: true, shiftKey: true }, "Ctrl+Shift+T"],
    [{ key: "Tab", ctrlKey: true }, "Ctrl+Tab"],
    [{ key: ",", ctrlKey: true }, "Ctrl+,"],
    [{ key: "[", ctrlKey: true }, "Ctrl+["],
    [{ key: "k", ctrlKey: true, altKey: true }, "Ctrl+Alt+K"],
    [{ key: "k", metaKey: true }, "Meta+K"],
    [{ key: "ArrowUp", ctrlKey: true }, "Ctrl+Up"],
    [{ key: "ArrowLeft", altKey: true }, "Alt+Left"],
    [{ key: " ", ctrlKey: true }, "Ctrl+Space"],
    [{ key: "Escape", ctrlKey: true }, "Ctrl+Escape"],
    [{ key: "PageDown", ctrlKey: true }, "Ctrl+PageDown"],
    [{ key: "F5" }, "F5"],
    [{ key: "F12", shiftKey: true }, "Shift+F12"],
    [{ key: "+", ctrlKey: true }, "Ctrl++"],
  ])("reads %j as %s", (init, want) => {
    expect(keysOfEvent(ev(init))).toBe(want);
  });

  it("puts the modifiers in the one order the file uses", () => {
    expect(keysOfEvent(ev({ key: "x", metaKey: true, shiftKey: true, altKey: true, ctrlKey: true }))).toBe(
      "Ctrl+Alt+Shift+Meta+X",
    );
  });

  it("gives nothing for a press of a modifier alone", () => {
    for (const key of ["Control", "Shift", "Alt", "Meta"]) {
      expect(keysOfEvent(ev({ key, ctrlKey: true }))).toBeNull();
    }
  });

  it("gives nothing for a key it has no name for, and for a dead key", () => {
    expect(keysOfEvent(ev({ key: "Dead", ctrlKey: true }))).toBeNull();
    expect(keysOfEvent(ev({ key: "Unidentified", ctrlKey: true }))).toBeNull();
    expect(keysOfEvent(ev({ key: "MediaPlayPause", ctrlKey: true }))).toBeNull();
  });

  it("gives nothing while an input method is composing", () => {
    expect(keysOfEvent(ev({ key: "a", ctrlKey: true, isComposing: true }))).toBeNull();
  });

  it("spells the key the same way whatever the caps lock state", () => {
    expect(keysOfEvent(ev({ key: "T", ctrlKey: true }))).toBe(keysOfEvent(ev({ key: "t", ctrlKey: true })));
  });
});

describe("normalizeKeys (mirrors the backend)", () => {
  it("writes keys one way", () => {
    expect(normalizeKeys("ctrl+t")).toBe("Ctrl+T");
    expect(normalizeKeys("Shift+ctrl+h")).toBe("Ctrl+Shift+H");
    expect(normalizeKeys("f5")).toBe("F5");
    expect(normalizeKeys("ctrl+pageup")).toBe("Ctrl+PageUp");
  });

  it("accepts the AI sidebar key, Ctrl+]", () => {
    expect(normalizeKeys("ctrl+]")).toBe("Ctrl+]");
    expect(keysOfEvent(ev({ key: "]", ctrlKey: true }))).toBe("Ctrl+]");
  });

  it.each(["", "T", "Shift+T", "Tab", "Ctrl", "Ctrl+", "Ctrl+Foo", "Ctrl+Ctrl+T", "F13"])("refuses %j", (text) => {
    expect(normalizeKeys(text)).toBeNull();
  });
});

const defaults = (): Binding[] => [
  { command: "terminal.next_tab", keys: "Ctrl+Tab", when: "focus:app", defaultKeys: "Ctrl+Tab" },
  { command: "session.new", keys: "Ctrl+T", when: "focus:app", defaultKeys: "Ctrl+T" },
  { command: "terminal.close_tab", keys: "Ctrl+W", when: "focus:terminal", defaultKeys: "Ctrl+W" },
  { command: "device.toggle_sidebar", keys: "Ctrl+[", when: "focus:app", defaultKeys: "Ctrl+[" },
  { command: "settings.open", keys: "Ctrl+,", when: "focus:app", defaultKeys: "Ctrl+," },
  { command: "palette.open", keys: "Ctrl+K", when: "focus:app", defaultKeys: "Ctrl+K" },
];

describe("chooseBinding (DESIGN.md 4.19.1)", () => {
  const all = new Set(defaults().map((b) => b.command));
  const pick = (keys: string, scope: Scope, handled = all, list = defaults()) =>
    chooseBinding(list, keys, scope, handled)?.command ?? null;

  it("finds the command bound to the key in the app scope", () => {
    expect(pick("Ctrl+T", "focus:app")).toBe("session.new");
    expect(pick("Ctrl+,", "focus:app")).toBe("settings.open");
  });

  it("finds nothing for a key nobody bound", () => {
    expect(pick("Ctrl+J", "focus:app")).toBeNull();
    expect(pick("Ctrl+J", "focus:terminal")).toBeNull();
  });

  it("Ctrl+W closes the tab when the terminal has the focus, and does nothing elsewhere (AC-35)", () => {
    expect(pick("Ctrl+W", "focus:terminal")).toBe("terminal.close_tab");
    expect(pick("Ctrl+W", "focus:app")).toBeNull();
  });

  it("falls back from the terminal to the app scope", () => {
    expect(pick("Ctrl+T", "focus:terminal")).toBe("session.new");
    expect(pick("Ctrl+K", "focus:terminal")).toBe("palette.open");
  });

  it("prefers the terminal binding over the app one for the same key", () => {
    const list = defaults().map((b) =>
      b.command === "terminal.close_tab" ? { ...b, keys: "Ctrl+T" } : b,
    );

    expect(pick("Ctrl+T", "focus:terminal", all, list)).toBe("terminal.close_tab");
    expect(pick("Ctrl+T", "focus:app", all, list)).toBe("session.new");
  });

  it("does not take a key for a command that has no handler yet, so the terminal still gets it", () => {
    const handled = new Set(["session.new", "settings.open", "terminal.close_tab", "terminal.next_tab"]);

    expect(pick("Ctrl+[", "focus:app", handled)).toBeNull();
    expect(pick("Ctrl+K", "focus:app", handled)).toBeNull();
    expect(pick("Ctrl+T", "focus:app", handled)).toBe("session.new");
  });

  it("skips a command with no handler and still tries the next scope", () => {
    const list = defaults().map((b) =>
      b.command === "terminal.close_tab" ? { ...b, keys: "Ctrl+T" } : b,
    );
    const handled = new Set(["session.new"]);

    expect(pick("Ctrl+T", "focus:terminal", handled, list)).toBe("session.new");
  });
});

describe("findConflict (RL-27)", () => {
  const withKeys = (command: string, keys: string): Binding[] =>
    defaults().map((b) => (b.command === command ? { ...b, keys } : b));

  it("is quiet when every key is its own", () => {
    expect(findConflict(defaults())).toBeNull();
  });

  it("names both commands when two share a key in one scope", () => {
    expect(findConflict(withKeys("session.new", "Ctrl+K"))).toEqual({
      keys: "Ctrl+K",
      commands: ["palette.open", "session.new"],
    });
  });

  it("allows the same key in different scopes", () => {
    expect(findConflict(withKeys("terminal.close_tab", "Ctrl+T"))).toBeNull();
  });

  it("is not fooled by spelling", () => {
    expect(findConflict(withKeys("session.new", "ctrl+k"))?.keys).toBe("Ctrl+K");
  });
});
