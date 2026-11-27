import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invoke(cmd, args),
  Channel: class {
    id = 42;
    onmessage: (frame: unknown) => void = () => {};
  },
}));

import {
  asConversationError,
  asResumeFailure,
  conversationClearAll,
  conversationDelete,
  conversationGetMeta,
  conversationList,
  conversationResume,
  liveAiApi,
} from "./api";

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
    await liveAiApi.send("thor", "hi", []);
    await liveAiApi.send(null, "hello", []);

    expect(invoke.mock.calls[0]?.[1]).toEqual({ device: "thor", text: "hi", refs: [], confirmLarge: false });
    expect(invoke.mock.calls[1]?.[1]).toEqual({ text: "hello", refs: [], confirmLarge: false });
  });

  it("sends the reference numbers it is given, and nothing else about them", async () => {
    const refs = [{ connection: "serial:COM5", fromLine: 12, count: 3 }];

    await liveAiApi.send("thor", "why", refs);

    expect(invoke.mock.calls[0]?.[1]).toEqual({ device: "thor", text: "why", refs, confirmLarge: false });
  });

  it("sends the other operations without a device", async () => {
    await liveAiApi.stop();
    await liveAiApi.newChat();
    await liveAiApi.switchEndpoint("lab");

    expect(invoke.mock.calls).toEqual([
      ["ai_stop", { interrupt: false }],
      ["ai_new", {}],
      ["ai_switch_endpoint", { endpointId: "lab" }],
    ]);
  });
});

describe("conversation history commands (T76)", () => {
  it("lists with only the fields that are set", async () => {
    await conversationList({ limit: 20 });
    await conversationList({
      limit: 20,
      device: "thor",
      query: "boot",
      cursor: "1:x",
      requestId: 7,
    });

    expect(invoke.mock.calls[0]).toEqual(["conversation_list", { limit: 20 }]);
    expect(invoke.mock.calls[1]).toEqual([
      "conversation_list",
      { limit: 20, device: "thor", query: "boot", cursor: "1:x", requestId: 7 },
    ]);
  });

  it("sends ids, never paths", async () => {
    await conversationGetMeta("20261122-100000-abcd");
    await conversationDelete("20261122-100000-abcd");
    await conversationResume("20261122-100000-abcd");
    await conversationResume("20261122-100000-abcd", "lab");
    await conversationClearAll();

    expect(
      invoke.mock.calls.map(([cmd, args]) => [cmd, Object.keys(args ?? {})]),
    ).toEqual([
      ["conversation_get_meta", ["id"]],
      ["conversation_delete", ["id"]],
      ["conversation_resume", ["id"]],
      ["conversation_resume", ["id", "endpointId"]],
      ["conversation_clear_all", []],
    ]);
  });

  it("rejects with the backend's kind object, and with failed for anything else", async () => {
    invoke.mockRejectedValueOnce({ kind: "in_use" });
    await expect(conversationDelete("x")).rejects.toEqual({ kind: "in_use" });
    invoke.mockRejectedValueOnce("boom");
    await expect(conversationClearAll()).rejects.toEqual({ kind: "failed" });
    invoke.mockRejectedValueOnce({ kind: "endpoint_missing", endpoint: "lab" });
    await expect(conversationResume("x")).rejects.toEqual({
      kind: "endpoint_missing",
      endpoint: "lab",
    });
    expect(asConversationError(undefined)).toEqual({ kind: "failed" });
    expect(asResumeFailure(42)).toEqual({ kind: "unreadable" });
  });
});
