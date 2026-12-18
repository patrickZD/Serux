// Open connections and getting back to them after a reload (T35e, DESIGN.md
// 4.14.3). Types mirror `src-tauri/src/session_list.rs`.
import { invoke } from "@tauri-apps/api/core";

import type { ConnectionStatus } from "../ssh/api";

/** `local` is a terminal on this computer (ADR-0049). It is not a connection to a device. */
export type ConnectionKind = "serial" | "ssh" | "local";

/** One open connection, as the window draws a tab and a status dot for it. */
export interface SessionView {
  connectionId: string;
  /** Absent for a local terminal, which belongs to no device (ADR-0049 D4). */
  deviceId?: string;
  kind: ConnectionKind;
  /** The name the person typed in the dialog. */
  name: string;
  status: ConnectionStatus;
  /** Why it is not connected, for the tab and the reconnect strip. */
  reason: string | null;
  /**
   * A local terminal whose shell ended by itself: its exit code. Absent while it
   * runs; `null` when the system gave none, which is never read as 0 (RL-09).
   */
  exitCode?: number | null;
  /** The shell a local terminal was started from, so it can be started again. */
  launchItem?: string;
  /** Where it goes: the port of a serial connection, `user@host:port` of an SSH one, the program of a local terminal. */
  target: string;
}

/**
 * What an open connection was opened with, for the settings window (F-SER-12).
 * Mirrors `src-tauri/src/session_settings.rs`. No password, key text or
 * passphrase is in it (RL-03): SSH carries only the name of the method.
 */
export type ConnectionSettings =
  | {
      kind: "serial";
      port: string;
      baudRate: number;
      dataBits: 5 | 6 | 7 | 8;
      parity: "none" | "even" | "odd";
      stopBits: 1 | 2;
      flowControl: "none" | "rtsCts" | "xonXoff";
      dtrOnOpen: boolean;
      rtsOnOpen: boolean;
      newline: "cr" | "lf" | "crlf";
      localEcho: boolean;
      charDelayMs: number;
      lineDelayMs: number;
    }
  | {
      kind: "ssh";
      host: string;
      port: number;
      user: string;
      auth: "password" | "keyboardInteractive" | "publicKey";
      hasPassphrase: boolean;
    };

/** The settings of an open connection, or `null` when it is not open (or is a local terminal). */
export async function getConnectionSettings(connectionId: string): Promise<ConnectionSettings | null> {
  try {
    return await invoke<ConnectionSettings | null>("session_settings", { connectionId });
  } catch (reason) {
    throw asError(reason);
  }
}

/** The backend rejects with `{ message }`. Anything else becomes a plain Error. */
function asError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return new Error(String((reason as { message: unknown }).message));
  }
  return new Error(String(reason));
}

/**
 * The connections the backend holds now. A window that has just loaded asks
 * this, so a serial port that stayed open across a reload is found again and
 * can be seen and closed (F-SER-10).
 */
export async function listSessions(): Promise<SessionView[]> {
  try {
    return await invoke<SessionView[]>("session_list");
  } catch (reason) {
    throw asError(reason);
  }
}
