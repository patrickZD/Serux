import { useCallback, useEffect, useRef, useState } from "react";

import type { Binding, KeymapState } from "./api";
import { chooseBinding, keysOfEvent, type Focus } from "./keymap";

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
  { command: "ai.ask_on_selection", keys: "Ctrl+I", when: "focus:terminal", defaultKeys: "Ctrl+I" },
  { command: "ai.send_to_chat", keys: "Ctrl+L", when: "focus:terminal", defaultKeys: "Ctrl+L" },
  {
    command: "console.takeover",
    keys: "Ctrl+Shift+H",
    when: "focus:terminal",
    defaultKeys: "Ctrl+Shift+H",
  },
  { command: "ai.stop", keys: "Escape", when: "focus:ai", defaultKeys: "Escape" },
  { command: "ai.close_chat", keys: "Ctrl+W", when: "focus:ai", defaultKeys: "Ctrl+W" },
  { command: "ai.chat_next", keys: "Ctrl+PageDown", when: "focus:ai", defaultKeys: "Ctrl+PageDown" },
  { command: "ai.chat_prev", keys: "Ctrl+PageUp", when: "focus:ai", defaultKeys: "Ctrl+PageUp" },
  { command: "settings.open", keys: "Ctrl+,", when: "focus:app", defaultKeys: "Ctrl+," },
  { command: "palette.open", keys: "Ctrl+K", when: "focus:app", defaultKeys: "Ctrl+K" },
  { command: "view.toggle_bottom", keys: "Ctrl+`", when: "focus:app", defaultKeys: "Ctrl+`" },
];

const FOCUS_OF: Readonly<Record<string, Focus>> = {
  terminal: "focus:terminal",
  composer: "focus:composer",
  ai: "focus:ai",
};

/** Where the focus is: the nearest marked ancestor decides (the input box sits inside the AI panel). */
function scopeOf(target: EventTarget | null): Focus {
  const marked = target instanceof Element ? target.closest("[data-focus-scope]") : null;
  return FOCUS_OF[marked?.getAttribute("data-focus-scope") ?? ""] ?? "focus:app";
}

/**
 * A handler may return `false` to say it did not take the key (no selection to
 * quote, nothing running). The key then goes on as if no command had it.
 */
export type KeyHandler = () => void | boolean;

/**
 * The window's key bindings and the one listener that runs them (DESIGN.md
 * 4.19.1). The listener sits on the document in the capture phase, so it sees a
 * key before xterm does and a matched key never reaches the device.
 *
 * Only a command that has a handler takes its key (and only if the handler does not
 * answer `false`): a command whose feature does
 * not exist yet leaves the key to the terminal. A held key does not repeat the
 * command. While a key is being recorded in the settings (`pause`) nothing runs.
 * Before the keys are read nothing runs either, rather than using stale ones.
 */
export function useKeymap(api: KeymapApi, handlers: Readonly<Record<string, KeyHandler>>) {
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
    // Capture phase, before xterm: every scope but the AI panel. The AI panel's keys wait for the
    // bubble phase below, so a menu or dialog in the panel that closes on Esc and stops the event
    // takes the key first, as it always did.
    const run = (e: KeyboardEvent, late: boolean) => {
      if (!loadedRef.current || pausedRef.current || e.repeat) {
        return;
      }
      const keys = keysOfEvent(e);
      if (keys === null) {
        return;
      }
      const handled = new Set(Object.keys(handlersRef.current));
      const hit = chooseBinding(bindingsRef.current, keys, scopeOf(e.target), handled);
      if (hit === null || (hit.when === "focus:ai") !== late) {
        return;
      }
      // Run first: a handler that finds nothing to do leaves the key to the device.
      if (handlersRef.current[hit.command]?.() === false) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    };
    // The WebView's own find bar must not open next to Serux's search (maintainer 2026-12-02).
    // The key is cancelled, not stopped: the terminal's own handler still sees it and opens
    // Serux's bar. Nothing else of a page's find (F3, Ctrl+G) has a use in the app.
    const cancelFind = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      const chord = (e.ctrlKey || e.metaKey) && !e.altKey;
      if ((chord && !e.shiftKey && (key === "f" || key === "g")) || key === "f3") {
        e.preventDefault();
      }
    };
    const early = (e: KeyboardEvent) => {
      cancelFind(e);
      run(e, false);
    };
    const late = (e: KeyboardEvent) => run(e, true);
    document.addEventListener("keydown", early, true);
    document.addEventListener("keydown", late);
    return () => {
      document.removeEventListener("keydown", early, true);
      document.removeEventListener("keydown", late);
    };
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
