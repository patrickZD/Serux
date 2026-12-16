import { act, cleanup, fireEvent, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Binding, KeymapState } from "./api";
import { useKeymap } from "./useKeymap";

afterEach(cleanup);

const b = (command: string, keys: string, when: Binding["when"]): Binding => ({
  command,
  keys,
  when,
  defaultKeys: keys,
});

const defaults = (): Binding[] => [
  b("terminal.next_tab", "Ctrl+Tab", "focus:app"),
  b("session.new", "Ctrl+T", "focus:app"),
  b("terminal.close_tab", "Ctrl+W", "focus:terminal"),
  b("device.toggle_sidebar", "Ctrl+[", "focus:app"),
  b("ai.toggle_sidebar", "Ctrl+]", "focus:app"),
  b("ai.ask_on_selection", "Ctrl+I", "focus:terminal"),
  b("ai.send_to_chat", "Ctrl+L", "focus:terminal"),
  b("console.takeover", "Ctrl+Shift+H", "focus:terminal"),
  b("ai.stop", "Escape", "focus:ai"),
  b("ai.close_chat", "Ctrl+W", "focus:ai"),
  b("ai.chat_next", "Ctrl+PageDown", "focus:ai"),
  b("ai.chat_prev", "Ctrl+PageUp", "focus:ai"),
  b("settings.open", "Ctrl+,", "focus:app"),
  b("palette.open", "Ctrl+K", "focus:app"),
  b("view.toggle_bottom", "Ctrl+`", "focus:app"),
];

function backend(over: Partial<KeymapState> = {}) {
  const state: KeymapState = { bindings: defaults(), problem: null, ...over };
  return {
    get: vi.fn(async () => state),
    set: vi.fn(async (list: Binding[]) => list),
  };
}

const setup = async (handlers: Record<string, () => void>, api = backend()) => {
  const hook = renderHook(() => useKeymap(api, handlers));
  await waitFor(() => expect(hook.result.current.loaded).toBe(true));
  return { hook, api };
};

/** Fires a key press; the result is false when the page's default was prevented. */
const press = (target: Element | Document | Window, init: KeyboardEventInit & { key: string }) =>
  fireEvent.keyDown(target, init);

describe("useKeymap loading", () => {
  it("is not loaded until the backend has answered", async () => {
    let answer: (s: KeymapState) => void = () => {};
    const api = { get: () => new Promise<KeymapState>((r) => (answer = r)), set: vi.fn() };

    const { result } = renderHook(() => useKeymap(api, {}));
    expect(result.current.loaded).toBe(false);
    await act(async () => answer({ bindings: defaults(), problem: null }));

    expect(result.current.loaded).toBe(true);
  });

  it("carries on with the built-in keys when the backend cannot be asked", async () => {
    const run = vi.fn();
    const api = { get: vi.fn(async () => Promise.reject(new Error("no backend"))), set: vi.fn() };

    const { result } = renderHook(() => useKeymap(api, { "session.new": run }));
    await waitFor(() => expect(result.current.loaded).toBe(true));
    press(document.body, { key: "t", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
    // The built-in table, including view.toggle_bottom (DESIGN.md 4.19).
    expect(result.current.bindings).toHaveLength(15);
  });

  it("exposes the reason the file was not used", async () => {
    const { hook } = await setup({}, backend({ problem: "keymap.toml: broken" }));

    expect(hook.result.current.problem).toBe("keymap.toml: broken");
  });

  it("uses the keys from the file", async () => {
    const run = vi.fn();
    const list = defaults().map((x) => (x.command === "session.new" ? { ...x, keys: "Ctrl+N" } : x));
    await setup({ "session.new": run }, backend({ bindings: list }));

    press(document.body, { key: "t", ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
    press(document.body, { key: "n", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
  });
});

describe("useKeymap dispatch", () => {
  it("runs the command for a key press and keeps the key from the page", async () => {
    const run = vi.fn();
    await setup({ "settings.open": run });

    const kept = press(document.body, { key: ",", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
    expect(kept).toBe(false);
  });

  it("stops the press from reaching xterm, which listens further in", async () => {
    const run = vi.fn();
    await setup({ "session.new": run });
    const inside = vi.fn();
    const box = document.createElement("div");
    box.addEventListener("keydown", inside);
    document.body.append(box);

    press(box, { key: "t", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
    expect(inside).not.toHaveBeenCalled();
    box.remove();
  });

  it("leaves a key alone when no command has it", async () => {
    const run = vi.fn();
    await setup({ "session.new": run });

    const kept = press(document.body, { key: "j", ctrlKey: true });

    expect(run).not.toHaveBeenCalled();
    expect(kept).toBe(true);
  });

  it("leaves a key alone when its command has no handler yet", async () => {
    await setup({ "session.new": vi.fn() });
    const inside = vi.fn();
    const box = document.createElement("div");
    box.addEventListener("keydown", inside);
    document.body.append(box);

    const kept = press(box, { key: "[", ctrlKey: true });

    expect(kept).toBe(true);
    expect(inside).toHaveBeenCalledTimes(1);
    box.remove();
  });

  it("runs the terminal command only when the focus is in a terminal", async () => {
    const close = vi.fn();
    await setup({ "terminal.close_tab": close });
    const term = document.createElement("div");
    term.dataset.focusScope = "terminal";
    const inner = document.createElement("textarea");
    term.append(inner);
    document.body.append(term);

    press(document.body, { key: "w", ctrlKey: true });
    expect(close).not.toHaveBeenCalled();
    press(inner, { key: "w", ctrlKey: true });

    expect(close).toHaveBeenCalledTimes(1);
    term.remove();
  });

  it("lets an app command run from inside a terminal too", async () => {
    const run = vi.fn();
    await setup({ "session.new": run });
    const term = document.createElement("div");
    term.dataset.focusScope = "terminal";
    document.body.append(term);

    press(term, { key: "t", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
    term.remove();
  });

  it("does not run again for a held key", async () => {
    const run = vi.fn();
    await setup({ "session.new": run });

    press(document.body, { key: "t", ctrlKey: true, repeat: true });

    expect(run).not.toHaveBeenCalled();
  });

  it("does nothing while a key is being recorded", async () => {
    const run = vi.fn();
    const { hook } = await setup({ "settings.open": run });

    act(() => hook.result.current.pause(true));
    const kept = press(document.body, { key: ",", ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
    expect(kept).toBe(true);
    act(() => hook.result.current.pause(false));
    press(document.body, { key: ",", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
  });

  it("uses the newest handler, not the one from when it was first drawn", async () => {
    const first = vi.fn();
    const second = vi.fn();
    const api = backend();
    const hook = renderHook(({ h }) => useKeymap(api, h), { initialProps: { h: { "session.new": first } } });
    await waitFor(() => expect(hook.result.current.loaded).toBe(true));

    hook.rerender({ h: { "session.new": second } });
    press(document.body, { key: "t", ctrlKey: true });

    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(1);
  });

  it("stops listening when it goes away", async () => {
    const run = vi.fn();
    const api = backend();
    const hook = renderHook(() => useKeymap(api, { "session.new": run }));
    await waitFor(() => expect(hook.result.current.loaded).toBe(true));

    hook.unmount();
    press(document.body, { key: "t", ctrlKey: true });

    expect(run).not.toHaveBeenCalled();
  });

  it("ignores a press made before the keys were read, rather than using stale ones", () => {
    const run = vi.fn();
    const api = { get: () => new Promise<KeymapState>(() => {}), set: vi.fn() };
    renderHook(() => useKeymap(api, { "session.new": run }));

    press(document.body, { key: "t", ctrlKey: true });

    expect(run).not.toHaveBeenCalled();
  });
});

/** An element that stands for a place in the window, with a field inside it for the key to land on. */
function place(scope: "terminal" | "composer" | "ai"): { field: HTMLElement; remove: () => void } {
  const outer = document.createElement("div");
  outer.dataset.focusScope = scope === "composer" ? "ai" : scope;
  let holder: HTMLElement = outer;
  if (scope === "composer") {
    holder = document.createElement("div");
    holder.dataset.focusScope = "composer";
    outer.append(holder);
  }
  const field = document.createElement("textarea");
  holder.append(field);
  document.body.append(outer);
  return { field, remove: () => outer.remove() };
}

describe("useKeymap AI keys (RL-27, AC-39)", () => {
  it("takes Ctrl+L in the terminal when the command acted, so the terminal does not see it", async () => {
    const send = vi.fn(() => true);
    await setup({ "ai.send_to_chat": send });
    const { field, remove } = place("terminal");
    const reached = vi.fn();
    field.addEventListener("keydown", reached);

    const kept = press(field, { key: "l", ctrlKey: true });

    expect(send).toHaveBeenCalledTimes(1);
    expect(kept).toBe(false);
    expect(reached).not.toHaveBeenCalled();
    remove();
  });

  it("leaves Ctrl+L and Ctrl+I to the device when the command did nothing (no selection)", async () => {
    const send = vi.fn(() => false);
    const ask = vi.fn(() => false);
    await setup({ "ai.send_to_chat": send, "ai.ask_on_selection": ask });
    const { field, remove } = place("terminal");
    const reached = vi.fn();
    field.addEventListener("keydown", reached);

    const keptL = press(field, { key: "l", ctrlKey: true });
    const keptI = press(field, { key: "i", ctrlKey: true });

    expect(send).toHaveBeenCalledTimes(1);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(keptL).toBe(true);
    expect(keptI).toBe(true);
    expect(reached).toHaveBeenCalledTimes(2);
    remove();
  });

  it("does not run Ctrl+I outside the terminal", async () => {
    const ask = vi.fn(() => true);
    await setup({ "ai.ask_on_selection": ask });
    const composer = place("composer");

    press(composer.field, { key: "i", ctrlKey: true });
    press(document.body, { key: "i", ctrlKey: true });

    expect(ask).not.toHaveBeenCalled();
    composer.remove();
  });

  it("runs Ctrl+L from the AI input box, and lets the key through when there is nothing to send", async () => {
    const send = vi.fn().mockReturnValueOnce(true).mockReturnValueOnce(false);
    await setup({ "ai.send_to_chat": send });
    const { field, remove } = place("composer");

    const first = press(field, { key: "l", ctrlKey: true });
    const second = press(field, { key: "l", ctrlKey: true });

    expect(send).toHaveBeenCalledTimes(2);
    expect(first).toBe(false);
    expect(second).toBe(true);
    remove();
  });

  it("sends Esc to the device from the terminal and never calls ai.stop there", async () => {
    const stop = vi.fn(() => false);
    await setup({ "ai.stop": stop });
    const { field, remove } = place("terminal");
    const reached = vi.fn();
    field.addEventListener("keydown", reached);

    const kept = press(field, { key: "Escape" });

    expect(stop).not.toHaveBeenCalled();
    expect(kept).toBe(true);
    expect(reached).toHaveBeenCalledTimes(1);
    remove();
  });

  it("runs ai.stop for Esc inside the AI panel and in its input box, and the popups in it still see the key", async () => {
    const stop = vi.fn(() => false);
    await setup({ "ai.stop": stop });
    const panel = place("ai");
    const box = place("composer");
    const reached = vi.fn();
    panel.field.addEventListener("keydown", reached);

    press(panel.field, { key: "Escape" });
    press(box.field, { key: "Escape" });

    expect(stop).toHaveBeenCalledTimes(2);
    expect(reached).toHaveBeenCalledTimes(1);
    panel.remove();
    box.remove();
  });

  it("does not run ai.stop when something inside the panel took the Esc first (a menu closing)", async () => {
    const stop = vi.fn(() => false);
    await setup({ "ai.stop": stop });
    const { field, remove } = place("composer");
    field.addEventListener("keydown", (e) => e.stopPropagation());

    press(field, { key: "Escape" });

    expect(stop).not.toHaveBeenCalled();
    remove();
  });

  it("lets ai.stop win over an app command that was given the same key", async () => {
    const stop = vi.fn(() => false);
    const toggle = vi.fn();
    const list = defaults().map((x) => (x.command === "ai.toggle_sidebar" ? { ...x, keys: "Escape" } : x));
    await setup({ "ai.stop": stop, "ai.toggle_sidebar": toggle }, backend({ bindings: list }));
    const { field, remove } = place("ai");

    press(field, { key: "Escape" });

    expect(stop).toHaveBeenCalledTimes(1);
    expect(toggle).not.toHaveBeenCalled();
    remove();
  });

  it("does not run ai.stop for Esc on the page outside the panel", async () => {
    const stop = vi.fn(() => false);
    await setup({ "ai.stop": stop });

    press(document.body, { key: "Escape" });

    expect(stop).not.toHaveBeenCalled();
  });

  it("follows a key changed in the settings for ai.stop", async () => {
    const stop = vi.fn(() => false);
    const list = defaults().map((x) => (x.command === "ai.stop" ? { ...x, keys: "Ctrl+Shift+S" } : x));
    await setup({ "ai.stop": stop }, backend({ bindings: list }));
    const panel = place("ai");

    press(panel.field, { key: "Escape" });
    expect(stop).not.toHaveBeenCalled();
    press(panel.field, { key: "S", ctrlKey: true, shiftKey: true });

    expect(stop).toHaveBeenCalledTimes(1);
    panel.remove();
  });
});

describe("useKeymap save", () => {
  it("sends the whole list with the change and shows what the backend kept", async () => {
    const { hook, api } = await setup({});

    await act(async () => hook.result.current.save("session.new", "ctrl+n"));

    const sent = api.set.mock.calls[0]?.[0] ?? [];
    expect(sent.find((x) => x.command === "session.new")?.keys).toBe("ctrl+n");
    expect(sent).toHaveLength(15);
    expect(hook.result.current.bindings.find((x) => x.command === "session.new")?.keys).toBe("ctrl+n");
  });

  it("changes nothing and passes the reason on when the save is refused", async () => {
    const api = backend();
    api.set.mockRejectedValueOnce(new Error("Ctrl+K is used by both palette.open and session.new"));
    const { hook } = await setup({}, api);

    await expect(act(async () => hook.result.current.save("session.new", "Ctrl+K"))).rejects.toThrow(
      "palette.open",
    );

    expect(hook.result.current.bindings.find((x) => x.command === "session.new")?.keys).toBe("Ctrl+T");
  });

  it("puts the defaults back with one call", async () => {
    const list = defaults().map((x) => (x.command === "session.new" ? { ...x, keys: "Ctrl+N" } : x));
    const api = backend({ bindings: list });
    api.set.mockImplementation(async () => defaults());
    const { hook } = await setup({}, api);

    await act(async () => hook.result.current.reset());

    expect(api.set).toHaveBeenCalledWith([]);
    expect(hook.result.current.bindings.find((x) => x.command === "session.new")?.keys).toBe("Ctrl+T");
  });

  it("uses a new key at once after it is saved", async () => {
    const run = vi.fn();
    const api = backend();
    const { hook } = await setup({ "session.new": run }, api);

    await act(async () => hook.result.current.save("session.new", "Ctrl+N"));
    press(document.body, { key: "t", ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
    press(document.body, { key: "n", ctrlKey: true });

    expect(run).toHaveBeenCalledTimes(1);
  });
});

// Maintainer 2026-12-02: the WebView's own find bar must never open next to Serux's search.
describe("useKeymap and the WebView's own find keys", () => {
  it.each([
    ["Ctrl+F", { key: "f", ctrlKey: true }],
    ["F3", { key: "F3" }],
    ["Ctrl+G", { key: "g", ctrlKey: true }],
  ])("cancels %s anywhere, so no browser find bar opens", async (_name, init) => {
    await setup({});

    const notCancelled = fireEvent.keyDown(document.body, init);

    expect(notCancelled).toBe(false);
  });

  it("still lets the key reach the terminal handler (it is cancelled, not stopped)", async () => {
    await setup({});
    const seen = vi.fn();
    document.addEventListener("keydown", seen);
    try {
      fireEvent.keyDown(document.body, { key: "f", ctrlKey: true });
    } finally {
      document.removeEventListener("keydown", seen);
    }

    expect(seen).toHaveBeenCalledTimes(1);
  });
});
