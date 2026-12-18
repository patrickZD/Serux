import { beforeEach, describe, expect, it, vi } from "vitest";

const { calls, channels, FakeChannel, state } = vi.hoisted(() => {
  const callList: { cmd: string; args: Record<string, unknown> }[] = [];
  const channelList: { onmessage: (m: unknown) => void }[] = [];
  class FakeChannelCtor {
    onmessage: (m: unknown) => void = () => {};
    constructor() {
      channelList.push(this);
    }
  }
  const st: { reply: unknown; fail: unknown } = { reply: undefined, fail: null };
  return { calls: callList, channels: channelList, FakeChannel: FakeChannelCtor, state: st };
});

vi.mock("@tauri-apps/api/core", () => ({
  Channel: FakeChannel,
  invoke: (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (state.fail !== null) {
      return Promise.reject(state.fail);
    }
    return Promise.resolve(state.reply);
  },
}));

import {
  asEndpointFailure,
  endpointDelete,
  endpointEfforts,
  endpointList,
  endpointSave,
  endpointSetDefault,
  endpointTest,
  type EndpointInput,
  type TestEvent,
} from "./endpointsApi";

/** The call or channel at `index`; the test fails if there is none. */
function callAt(index: number): { cmd: string; args: Record<string, unknown> } {
  const call = calls[index];
  if (call === undefined) {
    throw new Error(`no call at ${index}`);
  }
  return call;
}

function channelAt(index: number): { onmessage: (m: unknown) => void } {
  const channel = channels[index];
  if (channel === undefined) {
    throw new Error(`no channel at ${index}`);
  }
  return channel;
}

const input = (): EndpointInput => ({
  id: null,
  name: "Lab",
  protocol: "openai",
  baseUrl: "http://127.0.0.1:8000/v1",
  model: "qwen3",
  location: "private",
  effort: null,
  proxy: null,
  contextTokens: 32768,
  maxOutputTokens: null,
  vision: false,
  key: { kind: "keep" },
});

describe("endpoints api", () => {
  beforeEach(() => {
    calls.length = 0;
    channels.length = 0;
    state.reply = undefined;
    state.fail = null;
  });

  it("calls the commands the backend registers, with the argument names it reads", async () => {
    await endpointList();
    await endpointSave(input());
    await endpointDelete("lab");
    await endpointSetDefault("lab");
    expect(calls.map((c) => c.cmd)).toEqual([
      "endpoint_list",
      "endpoint_save",
      "endpoint_delete",
      "endpoint_set_default",
    ]);
    expect(callAt(1).args).toEqual({ input: input() });
    expect(callAt(2).args).toEqual({ id: "lab" });
    expect(callAt(3).args).toEqual({ id: "lab" });
  });

  it("asks the backend which effort levels a model accepts", async () => {
    state.reply = ["low", "medium", "high", "max"];
    expect(await endpointEfforts("claude-opus-4-6", "anthropic")).toEqual(["low", "medium", "high", "max"]);
    expect(callAt(0)).toEqual({ cmd: "endpoint_efforts", args: { model: "claude-opus-4-6", protocol: "anthropic" } });
  });

  it("sends the key only in the save call, as a set change", async () => {
    await endpointSave({ ...input(), key: { kind: "set", value: "sk-test" } });
    expect(JSON.stringify(callAt(0).args)).toContain("sk-test");
    expect(callAt(0).args).toMatchObject({ input: { key: { kind: "set", value: "sk-test" } } });
  });

  it("streams test events from the channel to the handler", async () => {
    const seen: TestEvent[] = [];
    const done = endpointTest("lab", (e) => seen.push(e));
    expect(callAt(0).cmd).toBe("endpoint_test");
    expect(callAt(0).args.id).toBe("lab");
    channelAt(0).onmessage({ kind: "text", text: "po" });
    channelAt(0).onmessage({ kind: "text", text: "ng" });
    await done;
    expect(seen).toEqual([
      { kind: "text", text: "po" },
      { kind: "text", text: "ng" },
    ]);
  });

  it("ignores a frame that is not an event and any frame after the test ended", async () => {
    const seen: TestEvent[] = [];
    const done = endpointTest("lab", (e) => seen.push(e));
    channelAt(0).onmessage("garbage");
    channelAt(0).onmessage({ kind: "mystery" });
    channelAt(0).onmessage(null);
    await done;
    channelAt(0).onmessage({ kind: "text", text: "late" });
    expect(seen).toEqual([]);
  });

  it("turns a backend failure into a code and a message", () => {
    expect(asEndpointFailure({ code: "auth", message: "no key" })).toEqual({ code: "auth", message: "no key" });
    expect(asEndpointFailure(new Error("boom"))).toEqual({ code: "unknown", message: "boom" });
    expect(asEndpointFailure("plain")).toEqual({ code: "unknown", message: "plain" });
    expect(asEndpointFailure(undefined).code).toBe("unknown");
  });

  it("rejects with the failure the backend sent", async () => {
    state.fail = { code: "invalid", message: "name must be 1 to 60 characters" };
    await expect(endpointSave(input())).rejects.toEqual({
      code: "invalid",
      message: "name must be 1 to 60 characters",
    });
  });
});
