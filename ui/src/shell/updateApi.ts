// Update check commands (T194, DESIGN.md 4.18.3, ADR-0073). Types mirror
// `src-tauri/src/update.rs`. Only Rust talks to the updater plugin; the window
// calls these commands and listens for the events they emit.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** A newer Serux the check found. Strings are shown as text (RL-15). */
export interface UpdateInfo {
  version: string;
  currentVersion: string;
  /** Release date as YYYY-MM-DD, when the manifest has one. */
  date: string | null;
  /** Release notes as plain text. */
  notes: string | null;
}

/** The answer to a manual check in Help, About and in settings (ADR-0073 D4). */
export type ManualCheck = { status: "available"; update: UpdateInfo } | { status: "upToDate" } | { status: "failed" };

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

/** The outcome of the last check, in seconds since the Unix epoch. */
export interface LastCheck {
  ok: boolean;
  at: number;
}

/** What the settings "Updates" page shows (DESIGN.md 4.18.3). */
export interface UpdateStatus {
  skippedVersion: string | null;
  lastCheck: LastCheck | null;
}

export interface UpdateApi {
  /** Once per start; `null` when the switch is off, nothing is new, or it failed. */
  checkStartup: () => Promise<UpdateInfo | null>;
  checkManual: () => Promise<ManualCheck>;
  /** Start downloading the offered version in the background; progress and ready arrive by event. */
  download: () => Promise<void>;
  /** Install the downloaded version now and restart. */
  install: () => Promise<void>;
  /** Skip only this version (ADR-0073 D6). */
  skip: (version: string) => Promise<void>;
  /** Offer the skipped version again. */
  clearSkip: () => Promise<void>;
  status: () => Promise<UpdateStatus>;
  onProgress: (handler: (progress: UpdateProgress) => void) => Promise<UnlistenFn>;
  /** The download and signature check finished; the package is ready to install. */
  onReady: (handler: (info: UpdateInfo) => void) => Promise<UnlistenFn>;
  /** The download or the signature check failed; the chip goes back to the offer. */
  onFailed: (handler: () => void) => Promise<UnlistenFn>;
}

export const liveUpdateApi: UpdateApi = {
  checkStartup: () => invoke<UpdateInfo | null>("update_check_startup"),
  checkManual: () => invoke<ManualCheck>("update_check_manual"),
  download: () => invoke<void>("update_download"),
  install: () => invoke<void>("update_install"),
  skip: (version) => invoke<void>("update_skip", { version }),
  clearSkip: () => invoke<void>("update_clear_skip"),
  status: () => invoke<UpdateStatus>("update_status"),
  onProgress: (handler) => listen<UpdateProgress>("update://progress", (event) => handler(event.payload)),
  onReady: (handler) => listen<UpdateInfo>("update://ready", (event) => handler(event.payload)),
  onFailed: (handler) => listen("update://failed", () => handler()),
};
