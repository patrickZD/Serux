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
  inlineToPanel,
  liveAiApi,
  liveInlineApi,
} from "./api";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue(undefined);
});

describe("live AI commands (T72 signatures, ADR-0062 keys)", () => {
  it("attaches the conversation of a key, without a device", async () => {
    invoke.mockResolvedValueOnce({ conversation: "c1", seq: 0, phase: "idle", items: [] });
    invoke.mockResolvedValueOnce({ conversation: "c2", seq: 0, phase: "idle", items: [] });

    await liveAiApi.attach("com:n60", () => {});
    await liveAiApi.attach(null, () => {});

    const [cmd, args] = invoke.mock.calls[0] ?? [];
    expect(cmd).toBe("ai_attach");
    expect(Object.keys(args ?? {})).toEqual(["key", "onEvent"]);
    expect(args?.key).toBe("com:n60");
    expect(invoke.mock.calls[1]?.[1]?.key).toBeNull();
  });

  it("detaches the channel by id, once", async () => {
    invoke.mockResolvedValueOnce({ conversation: "c1", seq: 0, phase: "idle", items: [] });
    const a = await liveAiApi.attach("com:n60", () => {});

    a.detach();
    a.detach();

    const detaches = invoke.mock.calls.filter(([cmd]) => cmd === "ai_detach");
    expect(detaches).toEqual([["ai_detach", { channelId: 42 }]]);
  });

  it("sends the key and the device of the tab, and leaves the device out when there is none", async () => {
    await liveAiApi.send("com:n60", "thor", "hi", []);
    await liveAiApi.send(null, null, "hello", []);

    expect(invoke.mock.calls[0]?.[1]).toEqual({ key: "com:n60", device: "thor", text: "hi", refs: [], confirmLarge: false, confirmedImages: [] });
    expect(invoke.mock.calls[1]?.[1]).toEqual({ key: null, text: "hello", refs: [], confirmLarge: false, confirmedImages: [] });
  });

  it("sends the reference numbers it is given, and nothing else about them", async () => {
    const refs = [{ connection: "serial:COM5", fromLine: 12, count: 3 }];

    await liveAiApi.send(null, "thor", "why", refs);

    expect(invoke.mock.calls[0]?.[1]).toEqual({ key: null, device: "thor", text: "why", refs, confirmLarge: false, confirmedImages: [] });
  });

  it("previews with the key", async () => {
    invoke.mockResolvedValueOnce({ text: "x", bytes: 1 });

    await liveAiApi.preview("com:n60", "thor", "why", []);

    expect(invoke.mock.calls[0]).toEqual(["ai_preview", { key: "com:n60", device: "thor", text: "why", refs: [] }]);
  });

  it("sends every other operation of a conversation with its key, and no device", async () => {
    invoke.mockResolvedValueOnce([]);
    await liveAiApi.stop("ssh:lab", true);
    await liveAiApi.retry("ssh:lab");
    await liveAiApi.continueSteps("ssh:lab");
    await liveAiApi.newChat("ssh:lab");
    await liveAiApi.switchEndpoint("ssh:lab", "lab");
    await liveAiApi.answerWeb("ssh:lab", "c1", "deny");
    await liveAiApi.answerUserAction("ssh:lab", "c2", true, "done");
    await liveAiApi.answerQuestion("ssh:lab", "c3", { action: "skip" });
    await liveAiApi.close("ssh:lab");

    expect(invoke.mock.calls).toEqual([
      ["ai_stop", { key: "ssh:lab", interrupt: true }],
      ["ai_retry", { key: "ssh:lab" }],
      ["ai_continue", { key: "ssh:lab" }],
      ["ai_new", { key: "ssh:lab" }],
      ["ai_switch_endpoint", { key: "ssh:lab", endpointId: "lab" }],
      ["ai_answer_web", { key: "ssh:lab", callId: "c1", answer: "deny" }],
      ["ai_answer_user_action", { key: "ssh:lab", callId: "c2", done: true, text: "done" }],
      ["ai_answer_question", { key: "ssh:lab", callId: "c3", reply: { action: "skip" } }],
      ["ai_close", { key: "ssh:lab" }],
    ]);
  });

  it("answers an approval card and lists the open cards with the key of the card's tab", async () => {
    invoke.mockResolvedValueOnce(undefined).mockResolvedValueOnce([]);
    await liveAiApi.answerApproval("ssh:lab", "a1", { kind: "reject", reason: "" });
    await liveAiApi.openApprovals("ssh:lab");

    expect(invoke.mock.calls).toEqual([
      ["ai_answer_approval", { key: "ssh:lab", actionId: "a1", answer: { kind: "reject", reason: "" } }],
      ["ai_open_approvals", { key: "ssh:lab" }],
    ]);
  });

  it("sends the general conversation's operations with a null key", async () => {
    invoke.mockResolvedValueOnce([]);
    await liveAiApi.stop(null);
    await liveAiApi.newChat(null);

    expect(invoke.mock.calls).toEqual([
      ["ai_stop", { key: null, interrupt: false }],
      ["ai_new", { key: null }],
    ]);
  });
});

// T149: the inline chat is a conversation of its own, so it never calls the side
// panel's commands.
describe("inline chat commands", () => {
  it("goes through the inline commands only", async () => {
    invoke.mockResolvedValueOnce({ conversation: "c", seq: 0, phase: "idle", items: [] });
    const attachment = await liveInlineApi.attach(null, () => {});
    attachment.detach();
    await liveInlineApi.send(null, "thor", "why", []);
    await liveInlineApi.stop(null, true);
    await liveInlineApi.newChat(null);
    await liveInlineApi.switchEndpoint(null, "lab");
    await liveInlineApi.answerWeb(null, "c1", "deny");
    await liveInlineApi.close("com:n60");

    expect(invoke.mock.calls.map((c) => c[0])).toEqual([
      "inline_attach",
      "inline_detach",
      "inline_send",
      "inline_stop",
      "inline_new",
      "inline_switch_endpoint",
      "inline_answer_web",
    ]);
    expect(invoke.mock.calls[2]?.[1]).toEqual({ device: "thor", text: "why", refs: [], confirmLarge: false });
  });

  it("refuses what the inline chat cannot have, without calling the backend", async () => {
    await expect(liveInlineApi.answerApproval(null, "a", { kind: "reject", reason: "" })).rejects.toBeTruthy();
    await expect(liveInlineApi.openApprovals(null)).resolves.toEqual([]);
    await expect(liveInlineApi.answerUserAction(null, "c", true, "")).rejects.toBeTruthy();
    await expect(liveInlineApi.answerQuestion(null, "c", { action: "skip" })).rejects.toBeTruthy();
    await expect(liveInlineApi.preview(null, null, "x", [])).rejects.toBeTruthy();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("moves to the side panel and says why it could not", async () => {
    await inlineToPanel("com:n210");
    // The tab the selection came from: the conversation goes on in that tab (ADR-0062 B10).
    expect(invoke).toHaveBeenCalledWith("inline_to_panel", { key: "com:n210" });
    invoke.mockRejectedValueOnce({ kind: "in_use" });
    await expect(inlineToPanel("com:n210")).rejects.toBe("in_use");

    invoke.mockRejectedValueOnce({ kind: "panel_busy" });
    await expect(inlineToPanel(null)).rejects.toBe("panel_busy");
    invoke.mockRejectedValueOnce("garbage");
    await expect(inlineToPanel(null)).rejects.toBe("failed");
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
    await conversationResume(null, "20261122-100000-abcd");
    await conversationResume("ssh:n210", "20261122-100000-abcd", "lab");
    await conversationClearAll();

    expect(
      invoke.mock.calls.map(([cmd, args]) => [cmd, Object.keys(args ?? {})]),
    ).toEqual([
      ["conversation_get_meta", ["id"]],
      ["conversation_delete", ["id"]],
      ["conversation_resume", ["key", "id"]],
      ["conversation_resume", ["key", "id", "endpointId"]],
      ["conversation_clear_all", []],
    ]);
    expect(invoke.mock.calls[3]?.[1]).toEqual({ key: "ssh:n210", id: "20261122-100000-abcd", endpointId: "lab" });
  });

  it("rejects with the backend's kind object, and with failed for anything else", async () => {
    invoke.mockRejectedValueOnce({ kind: "in_use" });
    await expect(conversationDelete("x")).rejects.toEqual({ kind: "in_use" });
    invoke.mockRejectedValueOnce("boom");
    await expect(conversationClearAll()).rejects.toEqual({ kind: "failed" });
    invoke.mockRejectedValueOnce({ kind: "endpoint_missing", endpoint: "lab" });
    await expect(conversationResume(null, "x")).rejects.toEqual({
      kind: "endpoint_missing",
      endpoint: "lab",
    });
    invoke.mockRejectedValueOnce({ kind: "unknown_connection" });
    await expect(conversationResume("ssh:gone", "x")).rejects.toEqual({ kind: "unknown_connection" });
    expect(asConversationError(undefined)).toEqual({ kind: "failed" });
    expect(asResumeFailure(42)).toEqual({ kind: "unreadable" });
  });
});
