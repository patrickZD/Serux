// Talks to the backend terminal commands (T19, ADR-0013). Terminal bytes go to
// the caller's sink and never through React state.
import { Channel, invoke } from "@tauri-apps/api/core";

import type { ViewRequest } from "./ViewSwitch";

export interface TerminalConnection {
  /** Send what the user typed. Empty input is ignored. */
  input(bytes: Uint8Array): Promise<void>;
  /**
   * Send confirmed pasted text through the session's send settings: line ending
   * and pauses (F-SER-06). Resolves true when the backend did it, false when it
   * does not manage this connection and the caller should type the text instead.
   */
  paste(text: string): Promise<boolean>;
  /** Tell the backend the on-screen terminal changed size. */
  resize(rows: number, cols: number): Promise<void>;
  /** Change how received bytes are shown. The stored bytes do not change. */
  setView(view: ViewRequest): Promise<void>;
  /** Close the session and stop delivering bytes. Safe to call twice. */
  close(): Promise<void>;
}

/** `receivedAtMs` is the host time of the first chunk in `bytes`, in epoch milliseconds. */
export type ByteSink = (bytes: Uint8Array, receivedAtMs: number) => void;

/** Bytes of time in front of every frame (`FRAME_HEADER_LEN` in src-tauri/src/terminal.rs). */
const FRAME_HEADER_LEN = 8;

/**
 * Split one frame into its time and its bytes. A frame is 8 bytes of epoch
 * milliseconds (big endian) and then the display bytes. The bytes are a view on
 * the same buffer, so a large batch is not copied. A message too short to hold
 * the time is refused with null.
 */
export function splitFrame(raw: Uint8Array): { receivedAtMs: number; bytes: Uint8Array } | null {
  if (raw.length < FRAME_HEADER_LEN) {
    return null;
  }
  const view = new DataView(raw.buffer, raw.byteOffset, FRAME_HEADER_LEN);
  // Epoch milliseconds stay below 2^53 for the next 280,000 years, so this is exact.
  const receivedAtMs = Number(view.getBigUint64(0));
  return { receivedAtMs, bytes: raw.subarray(FRAME_HEADER_LEN) };
}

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

/**
 * A channel that turns each backend frame into bytes and a time for `sink`. The
 * handler is returned so a caller that is given a ready-made channel can use the
 * same decoding. A malformed message is ignored, so it cannot break the terminal.
 */
export function newByteChannel(sink: ByteSink): {
  channel: Channel<unknown>;
  handler: (data: unknown) => void;
  stop: () => void;
} {
  let stopped = false;
  const handler = (data: unknown) => {
    if (stopped) {
      return;
    }
    const raw = toBytes(data);
    const frame = raw === null ? null : splitFrame(raw);
    if (frame !== null) {
      sink(frame.bytes, frame.receivedAtMs);
    }
  };
  const channel = new Channel<unknown>();
  channel.onmessage = handler;
  return { channel, handler, stop: () => void (stopped = true) };
}

/**
 * The commands that act on an open session. Separate from how the session was
 * opened, so the demo link (`terminal_open`) and a real serial or SSH session
 * (`session_open_*`, which own their channel) share them.
 */
function connectionOf(
  connectionId: string,
  stop: () => void,
  closeSession: () => Promise<void>,
): TerminalConnection {
  let closed = false;
  return {
    async input(bytes) {
      if (closed || bytes.length === 0) {
        return;
      }
      await invoke("terminal_input", { connectionId, bytes: Array.from(bytes) });
    },
    async paste(text) {
      if (closed || text.length === 0) {
        return false;
      }
      try {
        return await invoke<boolean>("session_paste", { connectionId, text });
      } catch (reason) {
        throw asError(reason);
      }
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
      stop();
      await closeSession();
    },
  };
}

/** What `newByteChannel` returns: the channel to hand to the open command, and how to silence it. */
export type ByteChannel = ReturnType<typeof newByteChannel>;

/**
 * Take hold of a session a `session_open_*` command already opened. That command
 * was given `bytes.channel` and returned the connection id. Closing ends the
 * connection, not just the view: a real connection has no use without its
 * screen, and `session_close` also writes the end of the record.
 *
 * Taking the whole `ByteChannel` rather than a loose `stop` function means a
 * caller cannot wire up the wrong one, and delivery really stops on close.
 */
export function attachTerminal(connectionId: string, bytes: ByteChannel): TerminalConnection {
  return connectionOf(connectionId, bytes.stop, () => closeSession(connectionId));
}

/**
 * End a connection the backend holds and write the end of its record. The same
 * command serves a serial port and an SSH connection. This is what a tab's close
 * button calls, whether or not this window ever held the connection's stream: a
 * window that reloaded must still be able to close what it finds.
 */
export async function closeSession(connectionId: string): Promise<void> {
  try {
    await invoke("session_close", { connectionId });
  } catch (reason) {
    throw asError(reason);
  }
}

/**
 * Attach this window to a connection that stayed open while the window
 * reloaded (DESIGN.md 4.14.3). The backend sends what the window missed through
 * the new channel, then goes live on it, so the sink sees one continuous
 * stream. `truncated` is true when the backend could not keep all of it and the
 * earlier output is only in the session record.
 *
 * The connection returned closes through `session_close`, like one attached
 * right after opening.
 */
export async function reattachTerminal(
  connectionId: string,
  sink: ByteSink,
): Promise<{ connection: TerminalConnection; truncated: boolean }> {
  const bytes = newByteChannel(sink);
  let truncated: boolean;
  try {
    truncated = await invoke<boolean>("session_reattach", {
      connectionId,
      onData: bytes.channel,
    });
  } catch (reason) {
    bytes.stop();
    throw asError(reason);
  }
  return { connection: attachTerminal(connectionId, bytes), truncated };
}

export async function openTerminal(
  connectionId: string,
  sink: ByteSink,
): Promise<TerminalConnection> {
  const { channel, stop } = newByteChannel(sink);
  let token: number;
  try {
    token = await invoke<number>("terminal_open", { connectionId, onData: channel });
  } catch (reason) {
    throw asError(reason);
  }
  // The token ties this close to this open. A re-open of the same id gets a
  // new token, so a late close cannot end the newer session.
  return connectionOf(connectionId, stop, async () => {
    await invoke("terminal_close", { connectionId, token });
  });
}
