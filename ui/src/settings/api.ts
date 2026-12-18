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
  /** How long conversation history is kept; separate from `retention` (DESIGN.md 4.9.13). */
  conversationRetention: Retention;
  scrollbackLines: number;
  /** A font list for the terminal. Empty means the built-in list. */
  fontFamily: string;
  /** Ask before closing a running session or the window (DESIGN.md 4.13.1). */
  confirmClose: boolean;
  /** The version whose what's-new pages were seen; `null` for none yet (DESIGN.md 3.1.13). */
  whatsNewSeen: string | null;
  /** Ask after an SSH password login whether to save the password (ADR-0050). */
  offerSavePassword: boolean;
  /** Open on the home page at start-up instead of the welcome page (AC-180). */
  skipWelcome: boolean;
  /** Check for a newer Serux once at start-up (ADR-0073). */
  checkUpdatesOnStart: boolean;
}

export interface SettingsState {
  settings: Settings;
  /** Why the file was not used, when it was not. */
  problem: string | null;
  /** Where session records are kept. Shown, not editable, in v0.1. */
  sessionsPath: string;
  /** Whether that path was chosen by the person (DESIGN.md 4.13.1). Absent from older mocks. */
  sessionsCustom?: boolean;
}

/** The folder in force after choosing one or going back to the default. */
export interface SessionsDirView {
  sessionsPath: string;
  sessionsCustom: boolean;
}

/** What the window uses before the backend answers, or when it cannot. */
export const DEFAULT_SETTINGS: Settings = {
  language: null,
  theme: null,
  fontSize: 13,
  retention: "30d",
  conversationRetention: "30d",
  scrollbackLines: 10000,
  fontFamily: "",
  confirmClose: true,
  whatsNewSeen: null,
  offerSavePassword: true,
  skipWelcome: false,
  checkUpdatesOnStart: true,
};

export const FONT_FAMILY_MAX = 200;

export const getSettings = (): Promise<SettingsState> => invoke<SettingsState>("settings_get");

export const setSettings = (settings: Settings): Promise<Settings> =>
  invoke<Settings>("settings_set", { settings });

/** Opens the system folder picker from the backend. `null` means it was closed. */
export const pickSessionsDir = (): Promise<string | null> =>
  invoke<string | null>("settings_pick_sessions_dir");

/** Saves the folder for new session records, or `null` for the default. */
export const setSessionsDir = (dir: string | null): Promise<SessionsDirView> =>
  invoke<SessionsDirView>("settings_set_sessions_dir", { dir });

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
