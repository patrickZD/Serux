import { useCallback, useState } from "react";

export const THEME_STORAGE_KEY = "serux.theme";
export type ThemePreference = "dark" | "light" | "system";
export type ResolvedTheme = "dark" | "light";
export const THEME_PREFERENCES: readonly ThemePreference[] = ["dark", "light", "system"];

/** The default for a fresh install is dark (ADR-0019). */
export const DEFAULT_PREFERENCE: ThemePreference = "dark";

export function resolveTheme(preference: ThemePreference, systemPrefersDark: boolean): ResolvedTheme {
  if (preference === "system") return systemPrefersDark ? "dark" : "light";
  return preference;
}

export function applyTheme(theme: ResolvedTheme): void {
  document.documentElement.setAttribute("data-theme", theme);
}

/** True until the user has confirmed a theme on the first-run prompt. */
export function needsThemeChoice(): boolean {
  if (typeof localStorage === "undefined") return true;
  return localStorage.getItem(THEME_STORAGE_KEY) === null;
}

export function readStoredPreference(): ThemePreference | null {
  if (typeof localStorage === "undefined") return null;
  const value = localStorage.getItem(THEME_STORAGE_KEY);
  return value === "dark" || value === "light" || value === "system" ? value : null;
}

export function persistPreference(preference: ThemePreference): void {
  if (typeof localStorage !== "undefined") localStorage.setItem(THEME_STORAGE_KEY, preference);
}

export function systemPrefersDarkNow(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return true;
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

type UseThemeOptions = {
  /** Overrides the operating system preference. Tests set this. */
  systemPrefersDark?: boolean;
};

/** Apply the stored theme (dark when none) and expose a setter that stores it. */
export function useTheme(options: UseThemeOptions = {}) {
  const systemDark = options.systemPrefersDark ?? systemPrefersDarkNow();
  const [preference, setPreferenceState] = useState<ThemePreference>(() => {
    const initial = readStoredPreference() ?? DEFAULT_PREFERENCE;
    applyTheme(resolveTheme(initial, systemDark));
    return initial;
  });

  const setPreference = useCallback(
    (next: ThemePreference) => {
      applyTheme(resolveTheme(next, systemDark));
      persistPreference(next);
      setPreferenceState(next);
    },
    [systemDark],
  );

  return { preference, setPreference };
}
