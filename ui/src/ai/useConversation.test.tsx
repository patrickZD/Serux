import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { ConvKey, Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { useConversation } from "./useConversation";

afterEach(cleanup);

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

async function mount(open = true, snapshot = blankSnapshot()) {
  const api = createFakeAi(snapshot);
  const hook = renderHook((p: { device: string | null; open: boolean; version: number }) =>
    useConversation(api, p.device, p.open, p.version),
    { initialProps: { device: "thor" as string | null, open, version: 0 } },
  );
  await waitFor(() => expect(hook.result.current.chat).not.toBeNull());
  return { api, hook };
}

describe("useConversation (DESIGN.md 4.9.9, 3.6)", () => {
  it("attaches once, without a device, and shows the snapshot", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 2, items: [user(1, "hi")] }));

    expect(api.attaches).toBe(1);
    expect(hook.result.current.chat?.items).toEqual([user(1, "hi")]);
      });

  it("attaches without any device and without a connection", async () => {
    const api = createFakeAi();
    const hook = renderHook(() => useConversation(api, null, false, 0));

    await waitFor(() => expect(hook.result.current.chat).not.toBeNull());
    expect(api.attaches).toBe(1);
  });

  it("builds items from the stream, completed twice replaces", async () => {
    const { api, hook } = await mount();

    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
      api.emit({ type: "item_completed", item: user(1, "ping") });
      api.emit({ type: "item_started", item: assistant(2, "") });
      api.emit({ type: "item_delta", itemId: 2, delta: "po" });
      api.emit({ type: "item_delta", itemId: 2, delta: "ng" });
      await Promise.resolve();
    });
    expect(hook.result.current.chat?.items).toEqual([user(1, "ping"), assistant(2, "pong")]);
    expect(hook.result.current.running).toBe(true);

    await act(async () => {
      api.emit({ type: "item_completed", item: assistant(2, "pong!") });
      api.emit({ type: "item_completed", item: assistant(2, "pong!") });
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 900 });
      await Promise.resolve();
    });
    expect(hook.result.current.chat?.items).toEqual([user(1, "ping"), assistant(2, "pong!")]);
    expect(hook.result.current.running).toBe(false);
  });

  it("keeps events that arrive before the snapshot does", async () => {
    const api = createFakeAi(blankSnapshot({ seq: 4 }));
    api.early = [{ type: "item_completed", item: user(1, "early") }];
    const hook = renderHook(() => useConversation(api, "thor", true, 0));

    await waitFor(() => expect(hook.result.current.chat?.items).toEqual([user(1, "early")]));
  });

  it("attaches again when an event is missing", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 1 }));
    api.setSnapshot(blankSnapshot({ seq: 9, items: [user(1, "fresh")] }));

    act(() => api.emitRaw({ seq: 5, conversation: "c1", type: "reset" }));

    await waitFor(() => expect(hook.result.current.chat?.items).toEqual([user(1, "fresh")]));
    expect(api.attaches).toBe(2);
  });

  it("keeps the time and model of the items it already showed when it attaches again", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 1 }));
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "qwen" });
      api.emit({ type: "item_completed", item: assistant(2, "pong") });
    });
    const before = hook.result.current.chat?.meta[2];
    expect(before?.model).toBe("qwen");
    api.setSnapshot(blankSnapshot({ seq: 9, items: [assistant(2, "pong")] }));

    act(() => api.emitRaw({ seq: 12, conversation: "c1", type: "reset" }));

    await waitFor(() => expect(api.attaches).toBe(2));
    await waitFor(() => expect(hook.result.current.chat?.seq).toBe(9));
    expect(hook.result.current.chat?.meta[2]).toEqual(before);
  });

  it("does not carry them into another conversation, whose items may reuse the numbers", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 1, conversation: "c1" }));
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "qwen" });
      api.emit({ type: "item_completed", item: assistant(2, "pong") });
    });
    api.setSnapshot(blankSnapshot({ seq: 9, conversation: "c2", items: [assistant(2, "other")] }));

    act(() => api.emitRaw({ seq: 12, conversation: "c1", type: "reset" }));

    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("c2"));
    expect(hook.result.current.chat?.meta[2]).toBeUndefined();
  });

  it("sends the text and reports whether it was taken", async () => {
    const { api, hook } = await mount();

    let taken = false;
    await act(async () => {
      taken = await hook.result.current.send("show version");
    });

    expect(taken).toBe(true);
    expect(api.calls).toEqual(["send:show version"]);
  });

  it("passes the references with the text", async () => {
    const { api, hook } = await mount();
    const refs = [{ connection: "serial:COM5", fromLine: 4, count: 2 }];

    await act(async () => {
      await hook.result.current.send("why", refs);
    });

    expect(api.sentRefs).toEqual([refs]);
  });

  it("does not send an empty or blank message", async () => {
    const { api, hook } = await mount();

    await act(async () => {
      expect(await hook.result.current.send("   \n")).toBe(false);
    });

    expect(api.calls).toEqual([]);
  });

  it("keeps the draft when the backend refuses, and says why", async () => {
    const { api, hook } = await mount();
    api.failNext("busy");

    await act(async () => {
      expect(await hook.result.current.send("again")).toBe(false);
    });

    expect(hook.result.current.opError).toBe("busy");
  });

  it("takes no endpoint to mean the empty state, from the list and from a refused send", async () => {
    const { api, hook } = await mount();
    expect(hook.result.current.noEndpoint).toBe(false);
    expect(hook.result.current.endpoint?.name).toBe("Lab vLLM");

    api.failNext("no_endpoint");
    await act(async () => {
      await hook.result.current.send("hi");
    });
    expect(hook.result.current.noEndpoint).toBe(true);

    api.setEndpoint(null);
    hook.rerender({ device: "thor", open: true, version: 1 });
    await waitFor(() => expect(hook.result.current.noEndpoint).toBe(true));
  });

  it("keeps the panel when an endpoint exists but cannot be used, and says that instead of 'none set up'", async () => {
    const { api, hook } = await mount();

    api.failNext("endpoint_unusable");
    await act(async () => {
      await hook.result.current.send("hi");
    });

    expect(hook.result.current.noEndpoint).toBe(false);
    expect(hook.result.current.opError).toBe("endpoint_unusable");
  });

  it("shows the empty state at once when no endpoint is configured", async () => {
    const api = createFakeAi();
    api.setEndpoint(null);
    const hook = renderHook(() => useConversation(api, "thor", true, 0));

    await waitFor(() => expect(hook.result.current.noEndpoint).toBe(true));
  });

  it("stop, retry, continue and new go to the backend", async () => {
    const { api, hook } = await mount();

    await act(async () => {
      await hook.result.current.stop();
      await hook.result.current.retry();
      await hook.result.current.continueSteps();
      await hook.result.current.newChat();
    });

    expect(api.calls).toEqual(["stop", "retry", "continue", "new"]);
  });

  it("one send is enough: the turn streams with no question in between (ADR-0048)", async () => {
    const { api, hook } = await mount();

    await act(async () => {
      await hook.result.current.send("show version");
    });
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "cloud-1", model: "m" });
      await Promise.resolve();
    });

    expect(api.calls).toEqual(["send:show version"]);
    expect(hook.result.current.chat?.phase).toBe("streaming");
    expect(Object.keys(hook.result.current)).not.toContain("consentDone");
    expect(Object.keys(hook.result.current.chat ?? {})).not.toContain("consent");
  });
});

describe("a conversation does not depend on the connection (DESIGN.md 3.6, AC-89)", () => {
  it("goes on after the last connection closes: still sends, still starts a new chat", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }));

    hook.rerender({ device: "thor", open: false, version: 0 });
    await act(async () => {
      expect(await hook.result.current.send("a general question")).toBe(true);
      await hook.result.current.newChat();
    });

    expect(hook.result.current.hasConnection).toBe(false);
    expect(hook.result.current.chat?.items).toHaveLength(2);
    expect(api.calls).toEqual(["send:a general question", "new"]);
  });

  it("does not lock when the backend still sends Closed", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "ping")] }));

    act(() => api.emit({ type: "closed" }));

    expect(hook.result.current.running).toBe(false);
    expect(hook.result.current.chat?.items).toHaveLength(1);
  });

  it("keeps the same conversation when a connection opens again", async () => {
    const { api, hook } = await mount(false, blankSnapshot({ items: [user(1, "old question")] }));

    hook.rerender({ device: "thor", open: true, version: 0 });

    expect(hook.result.current.chat?.items).toEqual([user(1, "old question")]);
    expect(api.attaches).toBe(1);
  });

  it("offers references that read a terminal only with a connection", async () => {
    const { hook } = await mount(true);
    expect(hook.result.current.canRefer).toBe(true);

    hook.rerender({ device: "thor", open: false, version: 0 });

    expect(hook.result.current.canRefer).toBe(false);
  });

  it("shows a refusal of the backend, such as no session, and keeps the draft", async () => {
    const { api, hook } = await mount(false);
    api.failNext("no_session");

    await act(async () => {
      expect(await hook.result.current.send("hi")).toBe(false);
    });

    expect(hook.result.current.opError).toBe("no_session");
  });

  it("follows New: Reset then conversation_changed, and later events are not dropped as foreign", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "old")] }));

    await act(async () => {
      api.emit({ type: "reset" });
      api.emit({ type: "conversation_changed", id: "c2" });
      api.emit({ type: "item_completed", item: user(1, "fresh") });
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 1 });
      await Promise.resolve();
    });

    expect(hook.result.current.chat?.conversation).toBe("c2");
    expect(hook.result.current.chat?.items).toEqual([user(1, "fresh")]);
    expect(api.attaches).toBe(1);
  });

  it("does not lose an event that follows conversation_changed in the same burst before the snapshot", async () => {
    const api = createFakeAi(blankSnapshot({ seq: 4 }));
    api.early = [
      { type: "reset" },
      { type: "conversation_changed", id: "c2" },
      { type: "item_completed", item: user(1, "early") },
    ];
    const hook = renderHook(() => useConversation(api, "thor", true, 0));

    await waitFor(() => expect(hook.result.current.chat?.items).toEqual([user(1, "early")]));
    expect(hook.result.current.chat?.conversation).toBe("c2");
  });

  it("detaches when the panel unmounts and before it attaches again", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 1 }));
    expect(api.detaches).toBe(0);

    api.setSnapshot(blankSnapshot({ seq: 9 }));
    act(() => api.emitRaw({ seq: 5, conversation: "c1", type: "reset" }));
    await waitFor(() => expect(api.attaches).toBe(2));
    expect(api.detaches).toBe(1);

    hook.unmount();
    expect(api.detaches).toBe(2);
  });

  it("sends the device of the selected tab, and none when there is no tab", async () => {
    const { api, hook } = await mount();

    await act(async () => void (await hook.result.current.send("one")));
    hook.rerender({ device: "other", open: true, version: 0 });
    await act(async () => void (await hook.result.current.send("two")));
    hook.rerender({ device: null, open: false, version: 0 });
    await act(async () => void (await hook.result.current.send("three")));

    expect(api.sentDevices).toEqual(["thor", "other", null]);
    expect(api.attaches).toBe(1);
  });
});

// ADR-0062, DESIGN.md 3.6 "窗口里的行为": the hook draws the key it is given from the window's store.
describe("useConversation over the window's store", () => {
  async function shared() {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", items: [user(1, "in A")] }), "A");
    api.setSnapshot(blankSnapshot({ conversation: "cb", items: [user(1, "in B")] }), "B");
    const store = createConversationStore(api);
    const hook = renderHook((p: { convKey: ConvKey }) => useConversation(api, "thor", true, 0, { store, key: p.convKey }), {
      initialProps: { convKey: "A" as ConvKey },
    });
    await waitFor(() => expect(hook.result.current.chat?.items).toEqual([user(1, "in A")]));
    return { api, store, hook };
  }

  it("shows the conversation of the key, and another key's after a switch, attaching each once", async () => {
    const { api, hook } = await shared();

    hook.rerender({ convKey: "B" });
    await waitFor(() => expect(hook.result.current.chat?.items).toEqual([user(1, "in B")]));
    hook.rerender({ convKey: "A" });

    expect(hook.result.current.chat?.items).toEqual([user(1, "in A")]);
    expect(hook.result.current.convKey).toBe("A");
    expect(api.attachedKeys).toEqual(["A", "B"]);
    expect(api.detaches).toBe(0);
  });

  it("sends, stops and starts anew with the key shown", async () => {
    const { api, hook } = await shared();
    hook.rerender({ convKey: "B" });
    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("cb"));

    await act(async () => {
      await hook.result.current.send("for B");
      await hook.result.current.stop();
      await hook.result.current.newChat();
    });

    expect(api.sentKeys).toEqual(["B"]);
    expect(api.keyedCalls).toEqual([
      { key: "B", call: "send:for B" },
      { key: "B", call: "stop" },
      { key: "B", call: "new" },
    ]);
  });

  it("keeps the error and the stop list with the key they came from", async () => {
    const { api, hook } = await shared();
    api.failNext("busy", "A");
    api.setStopList([{ group: "executed", command: "ls" }], "A");

    await act(async () => {
      await hook.result.current.send("refused");
      await hook.result.current.stop();
    });
    expect(hook.result.current.stopList).toHaveLength(1);
    hook.rerender({ convKey: "B" });
    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("cb"));

    expect(hook.result.current.opError).toBeNull();
    expect(hook.result.current.stopList).toBeNull();
    hook.rerender({ convKey: "A" });
    expect(hook.result.current.stopList).toHaveLength(1);
  });

  it("keeps a draft per key", async () => {
    const { hook } = await shared();

    act(() => hook.result.current.setDraft("typed in A"));
    hook.rerender({ convKey: "B" });
    expect(hook.result.current.draft).toBe("");
    act(() => hook.result.current.setDraft("typed in B"));
    hook.rerender({ convKey: "A" });

    expect(hook.result.current.draft).toBe("typed in A");
  });

  it("does not release the window's streams when it unmounts", async () => {
    const { api, hook } = await shared();

    hook.unmount();

    expect(api.detaches).toBe(0);
  });
});
