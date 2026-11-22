import { useCallback, useEffect, useRef, useState } from "react";

import type { Binding, KeymapState } from "./api";
import { chooseBinding, keysOfEvent, type Scope } from "./keymap";

/** What the hook needs from the backend, so a test can stand in for it. */
export interface KeymapApi {
  get: () => Promise<KeymapState>;
  set: (bindings: Binding[]) => Promise<Binding[]>;
}

/** The keys the window has when the backend cannot be asked (DESIGN.md 4.19). */
export const BUILT_IN: readonly Binding[] = [
  { command: "terminal.next_tab", keys: "Ctrl+Tab", when: "focus:app", defaultKeys: "Ctrl+Tab" },
  { command: "session.new", keys: "Ctrl+T", when: "focus:app", defaultKeys: "Ctrl+T" },
  { command: "terminal.close_tab", keys: "Ctrl+W", when: "focus:terminal", defaultKeys: "Ctrl+W" },
  { command: "device.toggle_sidebar", keys: "Ctrl+[", when: "focus:app", defaultKeys: "Ctrl+[" },
  { command: "ai.toggle_sidebar", keys: "Ctrl+]", when: "focus:app", defaultKeys: "Ctrl+]" },
  { command: "settings.open", keys: "Ctrl+,", when: "focus:app", defaultKeys: "Ctrl+," },
  { command: "palette.open", keys: "Ctrl+K", when: "focus:app", defaultKeys: "Ctrl+K" },
];

/** Where the focus is, for choosing the scope of a key press. */
function scopeOf(target: EventTarget | null): Scope {
  const inTerminal = target instanceof Element && target.closest('[data-focus-scope="terminal"]') !== null;
  return inTerminal ? "focus:terminal" : "focus:app";
}

/**
 * The window's key bindings and the one listener that runs them (DESIGN.md
 * 4.19.1). The listener sits on the document in the capture phase, so it sees a
 * key before xterm does and a matched key never reaches the device.
 *
 * Only a command that has a handler takes its key: a command whose feature does
 * not exist yet leaves the key to the terminal. A held key does not repeat the
 * command. While a key is being recorded in the settings (`pause`) nothing runs.
 * Before the keys are read nothing runs either, rather than using stale ones.
 */
export function useKeymap(api: KeymapApi, handlers: Readonly<Record<string, () => void>>) {
  const [loaded, setLoaded] = useState(false);
  const [bindings, setBindings] = useState<Binding[]>([...BUILT_IN]);
  const [problem, setProblem] = useState<string | null>(null);
  const apiRef = useRef(api);
  apiRef.current = api;
  const handlersRef = useRef(handlers);
  handlersRef.current = handlers;
  const bindingsRef = useRef<Binding[]>(bindings);
  const loadedRef = useRef(false);
  const pausedRef = useRef(false);

  const commit = useCallback((next: Binding[]) => {
    bindingsRef.current = next;
    setBindings(next);
  }, []);

  useEffect(() => {
    let alive = true;
    void (async () => {
      try {
        const state = await apiRef.current.get();
        if (alive) {
          commit(state.bindings);
          setProblem(state.problem);
        }
      } catch {
        // No backend to ask (a preview, a test): carry on with the built-in keys.
      }
      if (alive) {
        loadedRef.current = true;
        setLoaded(true);
      }
    })();
    return () => {
      alive = false;
    };
  }, [commit]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!loadedRef.current || pausedRef.current || e.repeat) {
        return;
      }
      const keys = keysOfEvent(e);
      if (keys === null) {
        return;
      }
      const handled = new Set(Object.keys(handlersRef.current));
      const hit = chooseBinding(bindingsRef.current, keys, scopeOf(e.target), handled);
      if (hit === null) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      handlersRef.current[hit.command]?.();
    };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, []);

  const send = useCallback(
    async (list: Binding[]) => {
      commit(await apiRef.current.set(list));
    },
    [commit],
  );

  /** Give one command a key. Rejects with the reason if the backend refuses it. */
  const save = useCallback(
    (command: string, keys: string) =>
      send(bindingsRef.current.map((b) => (b.command === command ? { ...b, keys } : b))),
    [send],
  );

  /** Back to the built-in keys. */
  const reset = useCallback(() => send([]), [send]);

  const pause = useCallback((on: boolean) => {
    pausedRef.current = on;
  }, []);

  return { loaded, bindings, problem, save, reset, pause };
}
