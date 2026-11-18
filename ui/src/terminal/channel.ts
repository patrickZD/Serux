// Talks to the backend terminal commands (T19, ADR-0013). Terminal bytes go to
// the caller's sink and never through React state.
import { Channel, invoke } from "@tauri-apps/api/core";

import type { ViewRequest } from "./ViewSwitch";

export interface TerminalConnection {
  /** Send what the user typed. Empty input is ignored. */
  input(bytes: Uint8Array): Promise<void>;
  /** Tell the backend the on-screen terminal changed size. */
  resize(rows: number, cols: number): Promise<void>;
  /** Change how received bytes are shown. The stored bytes do not change. */
  setView(view: ViewRequest): Promise<void>;
  /** Close the session and stop delivering bytes. Safe to call twice. */
  close(): Promise<void>;
}

export type ByteSink = (bytes: Uint8Array) => void;

/**
 * Tauri sends a raw body as an ArrayBuffer, and a small one as a plain array of
 * numbers. Anything else is ignored: a malformed message must not break the
 * terminal.
 */
function toBytes(data: unknown): Uint8Array | null {
  if (data instanceof ArrayBuffer) {
    return new Uint8Array(data);
  }
  if (data instanceof Uint8Array) {
    return data;
  }
  if (Array.isArray(data) && data.every((n) => typeof n === "number")) {
    return Uint8Array.from(data as number[]);
  }
  return null;
}

/** The backend rejects with `{ message }`. Turn that into a normal Error. */
function asError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return new Error(String((reason as { message: unknown }).message));
  }
  return new Error(String(reason));
}

export async function openTerminal(
  connectionId: string,
  sink: ByteSink,
): Promise<TerminalConnection> {
  let closed = false;
  const channel = new Channel<unknown>();
  channel.onmessage = (data) => {
    if (closed) {
      return;
    }
    const bytes = toBytes(data);
    if (bytes !== null) {
      sink(bytes);
    }
  };

  let token: number;
  try {
    token = await invoke<number>("terminal_open", { connectionId, onData: channel });
  } catch (reason) {
    throw asError(reason);
  }

  return {
    async input(bytes) {
      if (closed || bytes.length === 0) {
        return;
      }
      await invoke("terminal_input", { connectionId, bytes: Array.from(bytes) });
    },
    async resize(rows, cols) {
      if (closed) {
        return;
      }
      await invoke("terminal_resize", { connectionId, rows, cols });
    },
    async setView(view) {
      if (closed) {
        return;
      }
      await invoke("terminal_set_view", { connectionId, view });
    },
    async close() {
      if (closed) {
        return;
      }
      closed = true;
      // The token ties this close to this open. A re-open of the same id gets a
      // new token, so a late close cannot end the newer session.
      await invoke("terminal_close", { connectionId, token });
    },
  };
}
