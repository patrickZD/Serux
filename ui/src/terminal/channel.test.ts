import { afterEach, describe, expect, it, vi } from "vitest";

import { openTerminal } from "./channel";

// The Tauri bridge is replaced by recording fakes. These tests check how the
// module talks to the backend, not Tauri itself.
const { calls, channels, FakeChannel, state } = vi.hoisted(() => {
  const callList: Array<{ cmd: string; args: Record<string, unknown> }> = [];
  const channelList: Array<{ onmessage: (data: unknown) => void }> = [];
  const shared = { failNext: null as string | null, nextToken: 1 as number };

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
    return cmd === "terminal_open" ? Promise.resolve(state.nextToken++) : Promise.resolve();
  },
}));

afterEach(() => {
  calls.length = 0;
  channels.length = 0;
  state.failNext = null;
  state.nextToken = 1;
});

describe("openTerminal", () => {
  it("opens the backend session with the connection id and a channel", async () => {
    await openTerminal("com:demo", () => {});

    expect(calls).toHaveLength(1);
    expect(calls[0]?.cmd).toBe("terminal_open");
    expect(calls[0]?.args.connectionId).toBe("com:demo");
    expect(calls[0]?.args.onData).toBe(channels[0]);
  });

  it("hands every received message to the sink as bytes, in order", async () => {
    const got: Uint8Array[] = [];
    await openTerminal("a", (bytes) => got.push(bytes));

    channels[0]?.onmessage(new Uint8Array([1, 2]).buffer);
    channels[0]?.onmessage(new Uint8Array([3]).buffer);

    expect(got.map((b) => [...b])).toEqual([[1, 2], [3]]);
  });

  it("accepts a plain number array, which Tauri may send for small payloads", async () => {
    const got: Uint8Array[] = [];
    await openTerminal("a", (bytes) => got.push(bytes));

    channels[0]?.onmessage([65, 66]);

    expect(got.map((b) => [...b])).toEqual([[65, 66]]);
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

    channels[0]?.onmessage(new Uint8Array([9]).buffer);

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
