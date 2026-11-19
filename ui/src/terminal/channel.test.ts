import { afterEach, describe, expect, it, vi } from "vitest";

import {
  attachTerminal,
  closeSession,
  newByteChannel,
  openTerminal,
  reattachTerminal,
  splitFrame,
} from "./channel";

// The Tauri bridge is replaced by recording fakes. These tests check how the
// module talks to the backend, not Tauri itself.
const { calls, channels, FakeChannel, state } = vi.hoisted(() => {
  const callList: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const channelList: Array<{ onmessage: (data: unknown) => void }> = [];
  const shared = {
    failNext: null as string | null,
    nextToken: 1 as number,
    reattachTruncated: false,
  };

  class FakeChannelCtor {
    onmessage: (data: unknown) => void = () => {};

    constructor() {
      channelList.push(this);
    }
  }

  return { calls: callList, channels: channelList, FakeChannel: FakeChannelCtor, state: shared };
});

vi.mock("@tauri-apps/api/core", () => ({
  Channel: FakeChannel,
  invoke: (cmd: string, args: Record<string, unknown>): Promise<unknown> => {
    calls.push({ cmd, args });
    if (state.failNext !== null) {
      const message = state.failNext;
      state.failNext = null;
      return Promise.reject({ message });
    }
    if (cmd === "session_reattach") {
      return Promise.resolve(state.reattachTruncated);
    }
    return cmd === "terminal_open" ? Promise.resolve(state.nextToken++) : Promise.resolve();
  },
}));

afterEach(() => {
  calls.length = 0;
  channels.length = 0;
  state.failNext = null;
  state.nextToken = 1;
  state.reattachTruncated = false;
});

/** One batch as the backend sends it: 8 bytes of time (ms, big endian), then the bytes. */
function frame(ms: number, payload: number[]): ArrayBuffer {
  const out = new Uint8Array(8 + payload.length);
  new DataView(out.buffer).setBigUint64(0, BigInt(ms));
  out.set(payload, 8);
  return out.buffer;
}

describe("splitFrame", () => {
  it("separates the time from the bytes", () => {
    const got = splitFrame(new Uint8Array(frame(1_700_000_000_123, [104, 105])));

    expect(got?.receivedAtMs).toBe(1_700_000_000_123);
    expect([...(got?.bytes ?? [])]).toEqual([104, 105]);
  });

  it("keeps a time larger than 32 bits exact", () => {
    expect(splitFrame(new Uint8Array(frame(2 ** 40 + 7, [1])))?.receivedAtMs).toBe(2 ** 40 + 7);
  });

  it("accepts a frame with no bytes after the time", () => {
    expect(splitFrame(new Uint8Array(frame(5, [])))?.bytes.length).toBe(0);
  });

  it.each([0, 1, 7])("refuses a message of %d bytes, which cannot hold the time", (n) => {
    expect(splitFrame(new Uint8Array(n))).toBeNull();
  });

  it("does not copy the payload more than needed: it is a view on the same buffer", () => {
    const raw = new Uint8Array(frame(1, [9, 8, 7]));

    expect(splitFrame(raw)?.bytes.buffer).toBe(raw.buffer);
  });
});

describe("openTerminal", () => {
  it("opens the backend session with the connection id and a channel", async () => {
    await openTerminal("com:demo", () => {});

    expect(calls).toHaveLength(1);
    expect(calls[0]?.cmd).toBe("terminal_open");
    expect(calls[0]?.args.connectionId).toBe("com:demo");
    expect(calls[0]?.args.onData).toBe(channels[0]);
  });

  it("hands every received frame to the sink as bytes and a time, in order", async () => {
    const got: Array<{ bytes: number[]; at: number }> = [];
    await openTerminal("a", (bytes, at) => got.push({ bytes: [...bytes], at }));

    channels[0]?.onmessage(frame(1000, [1, 2]));
    channels[0]?.onmessage(frame(1016, [3]));

    expect(got).toEqual([
      { bytes: [1, 2], at: 1000 },
      { bytes: [3], at: 1016 },
    ]);
  });

  it("accepts a plain number array, which Tauri may send for small payloads", async () => {
    const got: number[][] = [];
    await openTerminal("a", (bytes) => got.push([...bytes]));

    channels[0]?.onmessage([...new Uint8Array(frame(1, [65, 66]))]);

    expect(got).toEqual([[65, 66]]);
  });

  it("ignores a frame too short to hold the time", async () => {
    const got: Uint8Array[] = [];
    await openTerminal("a", (bytes) => got.push(bytes));

    expect(() => channels[0]?.onmessage(new Uint8Array([1, 2, 3]).buffer)).not.toThrow();
    expect(got).toEqual([]);
  });

  it("ignores a message of an unknown shape instead of throwing", async () => {
    const got: Uint8Array[] = [];
    await openTerminal("a", (bytes) => got.push(bytes));

    expect(() => channels[0]?.onmessage({ not: "bytes" })).not.toThrow();
    expect(() => channels[0]?.onmessage(null)).not.toThrow();
    expect(got).toEqual([]);
  });

  it("sends typed input to the backend as a byte array", async () => {
    const term = await openTerminal("com:demo", () => {});
    await term.input(new Uint8Array([108, 115, 13]));

    const call = calls.find((c) => c.cmd === "terminal_input");
    expect(call?.args.connectionId).toBe("com:demo");
    expect(call?.args.bytes).toEqual([108, 115, 13]);
  });

  it("sends the new size when the terminal is resized", async () => {
    const term = await openTerminal("com:demo", () => {});
    await term.resize(30, 100);

    const call = calls.find((c) => c.cmd === "terminal_resize");
    expect(call?.args).toEqual({ connectionId: "com:demo", rows: 30, cols: 100 });
  });

  it("closes the backend session and stops delivering bytes after close", async () => {
    const got: Uint8Array[] = [];
    const term = await openTerminal("a", (bytes) => got.push(bytes));
    await term.close();

    channels[0]?.onmessage(frame(1, [9]));

    expect(calls.some((c) => c.cmd === "terminal_close" && c.args.connectionId === "a")).toBe(true);
    expect(got).toEqual([]);
  });

  it("closing twice sends only one close", async () => {
    const term = await openTerminal("a", () => {});
    await term.close();
    await term.close();

    expect(calls.filter((c) => c.cmd === "terminal_close")).toHaveLength(1);
  });

  it("does nothing on input or resize after close", async () => {
    const term = await openTerminal("a", () => {});
    await term.close();
    calls.length = 0;

    await term.input(new Uint8Array([1]));
    await term.resize(24, 80);

    expect(calls).toEqual([]);
  });

  it("rejects with the backend's message when the session cannot be opened", async () => {
    state.failNext = "session is already open";

    await expect(openTerminal("a", () => {})).rejects.toThrow("session is already open");
  });

  it("does not send an empty input", async () => {
    const term = await openTerminal("a", () => {});
    calls.length = 0;
    await term.input(new Uint8Array([]));

    expect(calls).toEqual([]);
  });

  it("tells the backend which view to show, with the shape it reads", async () => {
    const conn = await openTerminal("a", () => {});
    calls.length = 0;

    await conn.setView({ kind: "text", charset: "gbk" });
    await conn.setView({ kind: "hex" });

    expect(calls.map((c) => c.cmd)).toEqual(["terminal_set_view", "terminal_set_view"]);
    expect(calls[0]?.args).toEqual({ connectionId: "a", view: { kind: "text", charset: "gbk" } });
    expect(calls[1]?.args).toEqual({ connectionId: "a", view: { kind: "hex" } });
  });

  it("does not change the view after close", async () => {
    const conn = await openTerminal("a", () => {});
    await conn.close();
    calls.length = 0;

    await conn.setView({ kind: "hex" });

    expect(calls).toHaveLength(0);
  });

  it("closes with the token returned by open, not the connection id alone", async () => {
    const term = await openTerminal("a", () => {});
    await term.close();

    const close = calls.find((c) => c.cmd === "terminal_close");
    expect(close?.args).toEqual({ connectionId: "a", token: 1 });
  });
});

describe("attachTerminal (a session the backend already opened)", () => {
  it("does not call terminal_open: the session command owns the channel", () => {
    attachTerminal("com:n60-com", newByteChannel(() => {}));

    expect(calls.some((c) => c.cmd === "terminal_open")).toBe(false);
  });

  it("delivers frames from the channel it was given, in order", () => {
    const got: number[][] = [];
    const bytes = newByteChannel((b) => got.push([...b]));
    attachTerminal("com:n60-com", bytes);

    bytes.channel.onmessage(frame(1, [1, 2]));
    bytes.channel.onmessage(frame(2, [3]));

    expect(got).toEqual([[1, 2], [3]]);
  });

  it("closes through session_close, which also ends the record", async () => {
    const term = attachTerminal("com:n60-com", newByteChannel(() => {}));

    await term.close();

    expect(calls.find((c) => c.cmd === "session_close")?.args).toEqual({
      connectionId: "com:n60-com",
    });
    expect(calls.some((c) => c.cmd === "terminal_close")).toBe(false);
  });

  it("closing twice sends one close", async () => {
    const term = attachTerminal("a", newByteChannel(() => {}));

    await term.close();
    await term.close();

    expect(calls.filter((c) => c.cmd === "session_close")).toHaveLength(1);
  });

  it("stops delivering the moment it is closed", async () => {
    const got: number[][] = [];
    const bytes = newByteChannel((b) => got.push([...b]));
    const term = attachTerminal("a", bytes);

    await term.close();
    bytes.channel.onmessage(frame(1, [9]));

    expect(got).toEqual([]);
  });

  it("sends input and resize to the same connection id", async () => {
    const term = attachTerminal("ssh:t-ssh", newByteChannel(() => {}));

    await term.input(new Uint8Array([104]));
    await term.resize(30, 100);

    expect(calls.find((c) => c.cmd === "terminal_input")?.args.connectionId).toBe("ssh:t-ssh");
    expect(calls.find((c) => c.cmd === "terminal_resize")?.args).toEqual({
      connectionId: "ssh:t-ssh",
      rows: 30,
      cols: 100,
    });
  });

  it("does nothing on input, resize or view after close", async () => {
    const term = attachTerminal("a", newByteChannel(() => {}));
    await term.close();
    calls.length = 0;

    await term.input(new Uint8Array([1]));
    await term.resize(1, 1);
    await term.setView({ kind: "hex" });

    expect(calls).toHaveLength(0);
  });
});

describe("reattachTerminal (a window that reloaded)", () => {
  it("asks the backend to attach this window's channel to the connection", async () => {
    await reattachTerminal("com:n60-com", () => {});

    const call = calls.find((c) => c.cmd === "session_reattach");
    expect(call?.args.connectionId).toBe("com:n60-com");
    expect(call?.args.onData).toBe(channels[channels.length - 1]);
  });

  it("does not open a second session: it is the same connection", async () => {
    await reattachTerminal("com:n60-com", () => {});

    expect(calls.some((c) => c.cmd === "terminal_open")).toBe(false);
    expect(calls.some((c) => c.cmd === "session_open_serial")).toBe(false);
  });

  it("hands the replayed history and the live bytes to the sink, in order", async () => {
    const got: number[][] = [];
    await reattachTerminal("a", (bytes) => got.push([...bytes]));

    // The backend replays through the same channel, then goes live.
    channels[channels.length - 1]?.onmessage(frame(1, [1, 2]));
    channels[channels.length - 1]?.onmessage(frame(2, [3]));

    expect(got).toEqual([[1, 2], [3]]);
  });

  it("says whether the history was cut short, so the window can tell the person", async () => {
    state.reattachTruncated = true;

    const result = await reattachTerminal("a", () => {});

    expect(result.truncated).toBe(true);
  });

  it("says the history is whole when it is", async () => {
    state.reattachTruncated = false;

    const result = await reattachTerminal("a", () => {});

    expect(result.truncated).toBe(false);
  });

  it("closes through session_close like any other attached connection", async () => {
    const result = await reattachTerminal("a", () => {});

    await result.connection.close();

    expect(calls.find((c) => c.cmd === "session_close")?.args).toEqual({ connectionId: "a" });
  });

  it("stops delivering the moment it is closed, on the channel the backend was given", async () => {
    const got: number[][] = [];
    const result = await reattachTerminal("a", (bytes) => got.push([...bytes]));
    const given = calls.find((c) => c.cmd === "session_reattach")?.args.onData as {
      onmessage: (data: unknown) => void;
    };

    given.onmessage(frame(1, [1]));
    await result.connection.close();
    given.onmessage(frame(2, [9]));

    // Bytes before the close arrive; bytes after it do not.
    expect(got).toEqual([[1]]);
  });

  it("rejects with the backend's message when there is nothing to attach to", async () => {
    state.failNext = "session is not open";

    await expect(reattachTerminal("gone", () => {})).rejects.toThrow("session is not open");
  });

  it("silences its channel when the attach fails, so a stray frame cannot reach the screen", async () => {
    const got: number[][] = [];
    state.failNext = "session is not open";

    await reattachTerminal("gone", (bytes) => got.push([...bytes])).catch(() => undefined);
    // The backend may already have started sending before it reported the error.
    channels[channels.length - 1]?.onmessage(frame(1, [7]));

    expect(got).toEqual([]);
  });
});

describe("closeSession (a connection this window never held the stream of)", () => {
  it("asks the backend to end the connection and its record", async () => {
    await closeSession("com:n60-com");

    expect(calls.find((c) => c.cmd === "session_close")?.args).toEqual({
      connectionId: "com:n60-com",
    });
  });

  it("needs no channel, so a window that reloaded can close what it finds", async () => {
    await closeSession("ssh:n60-ssh");

    expect(calls).toHaveLength(1);
    expect(calls.some((c) => c.cmd === "terminal_open" || c.cmd === "session_reattach")).toBe(false);
  });

  it("rejects with the backend's message when the close fails", async () => {
    state.failNext = "the session could not be recorded";

    await expect(closeSession("com:a")).rejects.toThrow("the session could not be recorded");
  });
});
