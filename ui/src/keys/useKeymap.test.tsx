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
  b("settings.open", "Ctrl+,", "focus:app"),
  b("palette.open", "Ctrl+K", "focus:app"),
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
    expect(result.current.bindings).toHaveLength(7);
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

describe("useKeymap save", () => {
  it("sends the whole list with the change and shows what the backend kept", async () => {
    const { hook, api } = await setup({});

    await act(async () => hook.result.current.save("session.new", "ctrl+n"));

    const sent = api.set.mock.calls[0]?.[0] ?? [];
    expect(sent.find((x) => x.command === "session.new")?.keys).toBe("ctrl+n");
    expect(sent).toHaveLength(7);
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
