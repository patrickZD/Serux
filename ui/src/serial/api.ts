// Serial commands (T25). Types mirror `src-tauri/src/serial.rs`.
import { invoke } from "@tauri-apps/api/core";

export interface PortView {
  name: string;
  description: string;
  vidPid: string | null;
  serialNumber: string | null;
}

export type DataBits = 5 | 6 | 7 | 8;
export type Parity = "none" | "even" | "odd";
export type StopBits = 1 | 2;
export type FlowControl = "none" | "rtsCts" | "xonXoff";

/** Line parameters as the dialog collects them. Mirrors `LineParams` in serux-transport. */
export interface LineParams {
  baudRate: number;
  dataBits: DataBits;
  parity: Parity;
  stopBits: StopBits;
  flowControl: FlowControl;
  dtrOnOpen: boolean;
  rtsOnOpen: boolean;
}

export interface DisplayOptions {
  mode: "text" | "hex";
  charset: "utf8" | "gbk";
  perLineTimestamp: boolean;
}

export const DEFAULT_DISPLAY: DisplayOptions = {
  mode: "text",
  charset: "utf8",
  perLineTimestamp: true,
};

export interface SerialSessionForm {
  deviceId: string;
  connectionName: string;
  port: string;
  line: LineParams;
  display: DisplayOptions;
  send: SendOptionsValue;
}

/** Same limits as `BAUD_MIN` and `BAUD_MAX` in `serial/params.rs`. */
export const BAUD_MIN = 50;
export const BAUD_MAX = 4_000_000;
export const COMMON_BAUDS: readonly number[] = [9600, 19200, 38400, 57600, 115200, 921600];

export type Newline = "cr" | "lf" | "crlf";

/** Send-side settings (F-SER-06). Line ending, echo, and the paces. */
export interface SendOptionsValue {
  newline: Newline;
  localEcho: boolean;
  /** Pause after each character, in milliseconds. 0 for no pacing. */
  charDelayMs: number;
  /** Pause added after each line ending, in milliseconds. */
  lineDelayMs: number;
}

/** Same limit as `DELAY_MAX` in `serial/send.rs`. */
export const DELAY_MAX_MS = 5000;

export const DEFAULT_SEND_OPTIONS: SendOptionsValue = {
  newline: "crlf",
  localEcho: false,
  charDelayMs: 0,
  lineDelayMs: 0,
};

/** A whole number of milliseconds from 0 to `DELAY_MAX_MS`, or null. */
export function parseDelay(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const value = Number(trimmed);
  return value >= 0 && value <= DELAY_MAX_MS ? value : null;
}

export const DEFAULT_LINE: LineParams = {
  baudRate: 115200,
  dataBits: 8,
  parity: "none",
  stopBits: 1,
  flowControl: "none",
  dtrOnOpen: false,
  rtsOnOpen: false,
};

/** The backend rejects with `{ message }`. Turn any rejection into an Error. */
function asError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return new Error(String((reason as { message: unknown }).message));
  }
  return new Error(String(reason));
}

export async function listPorts(): Promise<PortView[]> {
  try {
    return await invoke<PortView[]>("serial_list_ports");
  } catch (reason) {
    throw asError(reason);
  }
}

/** A command that fixes a refused serial port. Only Linux has one. */
export interface PermissionHintView {
  command: string;
  needsRelogin: boolean;
}

export async function permissionHint(): Promise<PermissionHintView | null> {
  try {
    return await invoke<PermissionHintView | null>("serial_permission_hint");
  } catch (reason) {
    throw asError(reason);
  }
}
