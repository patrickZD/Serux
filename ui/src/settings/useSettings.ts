import i18next from "i18next";
import { useCallback, useEffect, useRef, useState } from "react";

import { persistLanguage, readStoredLanguage } from "../i18n";
import {
  applyTheme,
  persistPreference,
  readStoredPreference,
  resolveTheme,
  systemPrefersDarkNow,
} from "../theme/useTheme";
import { terminalFontFamily } from "../terminal/font";
import { DEFAULT_SETTINGS, type SessionsDirView, type Settings, type SettingsState } from "./api";

/** What the hook needs from the backend, so a test can stand in for it. */
export interface SettingsApi {
  get: () => Promise<SettingsState>;
  set: (settings: Settings) => Promise<Settings>;
  /** Choose the folder for session records, or `null` for the default. */
  setSessionsDir?: (dir: string | null) => Promise<SessionsDirView>;
}

async function applyLanguage(language: Settings["language"]): Promise<void> {
  if (language !== null) {
    await i18next.changeLanguage(language);
    persistLanguage(language);
  }
}

function applyAppearance(next: Settings): void {
  if (next.theme !== null) {
    persistPreference(next.theme);
    applyTheme(resolveTheme(next.theme, systemPrefersDarkNow()));
  }
  document.documentElement.style.setProperty("--srx-font-size", `${next.fontSize}px`);
  // Code in the chat and other monospace text use the terminal's font, so a
  // command looks the same in both places (DESIGN.md 3.1.10).
  document.documentElement.style.setProperty("--srx-font-mono", terminalFontFamily(next.fontFamily));
}

/**
 * The window's copy of the settings file (DESIGN.md 4.13.1). Language and theme
 * are also kept in localStorage, but only as a cache for the first paint: the
 * file wins. A choice made before the file existed is moved into it, except when
 * the file could not be read, because writing then would replace a file the
 * person may want to fix by hand.
 *
 * A change is written first and shown second. If the write fails nothing on the
 * screen changes and the caller gets the reason; the window never pretends a
 * setting was saved. Writes run one at a time, each on top of the last.
 */
export function useSettings(api: SettingsApi) {
  const [loaded, setLoaded] = useState(false);
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [problem, setProblem] = useState<string | null>(null);
  const [sessionsPath, setSessionsPath] = useState("");
  const [sessionsCustom, setSessionsCustom] = useState(false);
  const apiRef = useRef(api);
  apiRef.current = api;
  const current = useRef<Settings>(DEFAULT_SETTINGS);
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const readable = useRef(true);

  const commit = useCallback((next: Settings) => {
    current.current = next;
    setSettings(next);
  }, []);

  const write = useCallback(
    (patch: Partial<Settings>): Promise<void> => {
      const run = async () => {
        const saved = await apiRef.current.set({ ...current.current, ...patch });
        await applyLanguage(saved.language);
        applyAppearance(saved);
        commit(saved);
      };
      // A failed write must not stop the ones queued behind it.
      const result = chain.current.then(run, run);
      chain.current = result.catch(() => {});
      return result;
    },
    [commit],
  );

  /** Move a language or theme the cache holds and the file lacks into the file. */
  const adopt = useCallback(async (): Promise<void> => {
    if (!readable.current) {
      return;
    }
    const patch: Partial<Settings> = {};
    const language = readStoredLanguage();
    if (language !== null && language !== current.current.language) {
      patch.language = language;
    }
    const theme = readStoredPreference();
    if (theme !== null && theme !== current.current.theme) {
      patch.theme = theme;
    }
    if (Object.keys(patch).length > 0) {
      await write(patch);
    }
  }, [write]);

  useEffect(() => {
    let alive = true;
    void (async () => {
      let state: SettingsState | null = null;
      try {
        state = await apiRef.current.get();
      } catch {
        // No backend to ask (a preview, a test): carry on with the defaults.
      }
      if (!alive) {
        return;
      }
      if (state !== null) {
        readable.current = state.problem === null;
        setProblem(state.problem);
        setSessionsPath(state.sessionsPath);
        setSessionsCustom(state.sessionsCustom ?? false);
        await applyLanguage(state.settings.language);
        applyAppearance(state.settings);
        commit(state.settings);
      }
      if (alive) {
        setLoaded(true);
      }
      if (state !== null && state.problem === null) {
        await adopt().catch(() => {});
      }
    })();
    return () => {
      alive = false;
    };
    // Runs once, at start; `adopt` only reads refs and the stable `write`.
  }, []);

  const adoptCachedChoices = useCallback(async (): Promise<void> => {
    // Best effort: the choice is already applied and cached, so a failed write is
    // not a reason to stop the person getting to the window.
    await adopt().catch(() => {});
  }, [adopt]);

  // Rejects with the backend's reason; the shown path changes only on success.
  const chooseSessionsDir = useCallback(async (dir: string | null): Promise<void> => {
    const set = apiRef.current.setSessionsDir;
    if (set === undefined) {
      throw new Error("not available");
    }
    const view = await set(dir);
    setSessionsPath(view.sessionsPath);
    setSessionsCustom(view.sessionsCustom);
  }, []);

  return {
    loaded,
    settings,
    problem,
    sessionsPath,
    sessionsCustom,
    chooseSessionsDir,
    update: write,
    adoptCachedChoices,
  };
}
