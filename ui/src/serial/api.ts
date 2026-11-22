// Serial commands (T25). Types mirror `src-tauri/src/serial.rs`.
import { invoke } from "@tauri-apps/api/core";

import { newByteChannel, type ByteChannel, type ByteSink } from "../terminal/channel";

export interface PortView {
  /** `usb`, `bluetooth`, `pci` or `other`. */
  kind: "usb" | "bluetooth" | "pci" | "other";
  name: string;
  description: string;
  vidPid: string | null;
  serialNumber: string | null;
}

/**
 * What the port table says a port is (DESIGN.md 4.4.1). A Bluetooth port is
 * named as one, followed by the paired device when Windows knows it; any other
 * port by what the adapter calls itself, or by its kind when it says nothing.
 */
export function portWords(p: Pick<PortView, "kind" | "description">, t: (key: string) => string): string {
  if (p.kind === "bluetooth") {
    const kind = t("serial.kind.bluetooth");
    return p.description !== "" ? `${kind} · ${p.description}` : kind;
  }
  return p.description !== "" ? p.description : t(`serial.kind.${p.kind}`);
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

/** The settings a device's serial connection was last opened with (F-SER-11). */
export interface LastSerial {
  port: string;
  baudRate: number;
  dataBits: DataBits;
  parity: Parity;
  stopBits: StopBits;
  flowControl: FlowControl;
}

/** The last serial settings of a device, or null when it never had a serial connection. */
export async function lastSerial(deviceId: string): Promise<LastSerial | null> {
  try {
    return await invoke<LastSerial | null>("session_last_serial", { deviceId });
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

/** The backend rejects opening a port with this. `kind` lets the dialog switch on it. */
export interface OpenFailure {
  kind: string;
  message: string;
  /** The connection in the way, for `kind = "nameTaken"` (F-SER-10). */
  blockedBy: string | null;
}

/** Turn whatever the call rejected with into an `OpenFailure`. */
export function asOpenFailure(reason: unknown): OpenFailure {
  if (typeof reason === "object" && reason !== null && "kind" in reason && "message" in reason) {
    const r = reason as { kind: unknown; message: unknown; blockedBy?: unknown };
    return {
      kind: String(r.kind),
      message: String(r.message),
      blockedBy: typeof r.blockedBy === "string" ? r.blockedBy : null,
    };
  }
  if (reason instanceof Error) {
    return { kind: "error", message: reason.message, blockedBy: null };
  }
  return { kind: "error", message: String(reason), blockedBy: null };
}

const FAILURE_KEYS: Readonly<Record<string, string>> = {
  portInUse: "serial.failure.portInUse",
  accessDenied: "serial.failure.accessDenied",
  portGone: "serial.failure.portGone",
  portUnavailable: "serial.failure.portUnavailable",
  invalidSetting: "serial.failure.invalidSetting",
  invalidName: "serial.failure.invalidName",
  recordFailed: "serial.failure.recordFailed",
  nameTaken: "serial.name.taken",
};

/**
 * The sentence for a failure kind in the user's language. The backend's
 * `message` is English and is never shown; an unknown kind gets a generic line.
 */
export function failureWords(kind: string, t: (key: string) => string): string {
  return t(FAILURE_KEYS[kind] ?? "serial.failure.other");
}

/** Bytes that arrived before the window was ready for them, with their time. */
export interface EarlyBytes {
  bytes: Uint8Array;
  receivedAtMs: number;
}

/** A serial connection the backend has opened, and the screen stream it made for it. */
export interface OpenedSerial {
  connectionId: string;
  /** The channel the backend writes to. Closing goes through `attachTerminal`. */
  bytes: ByteChannel;
  /** What arrived while the open call was still returning, oldest first. */
  early: readonly EarlyBytes[];
  /**
   * Hand the live stream to `sink`. The bytes in `early` are the caller's to
   * show first; from here on every byte goes to `sink` and none to `early`.
   */
  takeOver(sink: ByteSink): void;
}

/**
 * Open a serial connection from the dialog's form. The backend owns the screen
 * stream, so the channel is made here and handed to it; the call resolves once
 * the port is open and recorded.
 *
 * A port can speak the moment it opens, before this call returns and before the
 * tab and panel exist. Those bytes are kept in `early` and given to the panel
 * once, so the first output is neither lost nor shown twice. `display` is not
 * sent: only the window uses it.
 */
export async function openSerial(
  form: SerialSessionForm,
  /** Called with a frame that reaches a channel after the open failed. Tests use it to see that none does. */
  onStray: ByteSink = () => {},
): Promise<OpenedSerial> {
  const early: EarlyBytes[] = [];
  let live: ByteSink | null = null;
  let failed = false;
  // Until `takeOver`, bytes wait in `early`: there is no panel to show them yet.
  const bytes = newByteChannel((b, at) => {
    if (failed) {
      onStray(b, at);
    } else if (live === null) {
      early.push({ bytes: b, receivedAtMs: at });
    } else {
      live(b, at);
    }
  });
  const { display: _display, ...wire } = form;
  void _display;
  try {
    const opened = await invoke<{ connectionId: string; token: number }>("session_open_serial", {
      form: wire,
      onData: bytes.channel,
    });
    return {
      connectionId: opened.connectionId,
      bytes,
      early,
      takeOver(next) {
        live = next;
      },
    };
  } catch (reason) {
    failed = true;
    bytes.stop();
    throw asOpenFailure(reason);
  }
}
