// Recent sessions (T36, T40, DESIGN.md 4.14.4). Type mirrors
// `src-tauri/src/recent_commands.rs`.
import { invoke } from "@tauri-apps/api/core";

/** One recently used device and kind of connection, newest first. */
export interface RecentEntry {
  /** The session folder name: unique, so it serves as an id. */
  sessionName: string;
  deviceId: string;
  /** The device's name when the session started. */
  deviceName: string;
  kind: "serial" | "ssh";
  /** RFC 3339. */
  startedAt: string;
}

export const listRecent = (): Promise<RecentEntry[]> => invoke<RecentEntry[]>("session_recent");
