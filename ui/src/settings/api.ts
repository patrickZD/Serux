// Settings commands (T38, DESIGN.md 4.13.1). Types mirror `src-tauri/src/settings.rs`.
import { invoke } from "@tauri-apps/api/core";

export type SettingsLanguage = "zh" | "en";
export type SettingsTheme = "dark" | "light" | "system";
export type Retention = "7d" | "30d" | "90d" | "never";

export const FONT_SIZE_MIN = 12;
export const FONT_SIZE_MAX = 18;
export const SCROLLBACK_MIN = 1000;
export const SCROLLBACK_MAX = 100000;
export const RETENTIONS: readonly Retention[] = ["7d", "30d", "90d", "never"];

export interface Settings {
  /** `null` until the person has chosen one. */
  language: SettingsLanguage | null;
  theme: SettingsTheme | null;
  fontSize: number;
  retention: Retention;
  scrollbackLines: number;
  /** A font list for the terminal. Empty means the built-in list. */
  fontFamily: string;
  /** Skip the welcome page at start and open the home page (DESIGN.md 3.7). */
  skipWelcome: boolean;
}

export interface SettingsState {
  settings: Settings;
  /** Why the file was not used, when it was not. */
  problem: string | null;
  /** Where session records are kept. Shown, not editable, in v0.1. */
  sessionsPath: string;
}

/** What the window uses before the backend answers, or when it cannot. */
export const DEFAULT_SETTINGS: Settings = {
  language: null,
  theme: null,
  fontSize: 13,
  retention: "30d",
  scrollbackLines: 10000,
  fontFamily: "",
  skipWelcome: false,
};

export const FONT_FAMILY_MAX = 200;

export const getSettings = (): Promise<SettingsState> => invoke<SettingsState>("settings_get");

export const setSettings = (settings: Settings): Promise<Settings> =>
  invoke<Settings>("settings_set", { settings });

/** The backend rejects with `{ message }`. Anything else becomes a plain Error. */
export function asSettingsError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return new Error(String((reason as { message: unknown }).message));
  }
  return new Error(String(reason));
}
