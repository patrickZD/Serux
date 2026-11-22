import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args),
  Channel: class {
    id = 42;
    onmessage: (frame: unknown) => void = () => {};
  },
}));

import { liveAiApi } from "./api";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

describe("live AI commands (T72 signatures)", () => {
  it("attaches without a device", async () => {
    invoke.mockResolvedValueOnce({ conversation: "c1", seq: 0, phase: "idle", items: [] });

    await liveAiApi.attach(() => {});

    const [cmd, args] = invoke.mock.calls[0] ?? [];
    expect(cmd).toBe("ai_attach");
    expect(Object.keys(args ?? {})).toEqual(["onEvent"]);
  });

  it("detaches the channel by id, once", async () => {
    invoke.mockResolvedValueOnce({ conversation: "c1", seq: 0, phase: "idle", items: [] });
    const a = await liveAiApi.attach(() => {});

    a.detach();
    a.detach();

    const detaches = invoke.mock.calls.filter(([cmd]) => cmd === "ai_detach");
    expect(detaches).toEqual([["ai_detach", { channelId: 42 }]]);
  });

  it("sends the device of the tab, and leaves it out when there is none", async () => {
    await liveAiApi.send("thor", "hi");
    await liveAiApi.send(null, "hello");

    expect(invoke.mock.calls[0]?.[1]).toEqual({ device: "thor", text: "hi", refs: [], confirmLarge: false });
    expect(invoke.mock.calls[1]?.[1]).toEqual({ text: "hello", refs: [], confirmLarge: false });
  });

  it("sends the other operations without a device", async () => {
    await liveAiApi.stop();
    await liveAiApi.newChat();
    await liveAiApi.switchEndpoint("lab");

    expect(invoke.mock.calls).toEqual([
      ["ai_stop", {}],
      ["ai_new", {}],
      ["ai_switch_endpoint", { endpointId: "lab" }],
    ]);
  });
});
