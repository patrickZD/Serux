import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { Item } from "./api";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { useConversation } from "./useConversation";

afterEach(cleanup);

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

async function mount(open = true, snapshot = blankSnapshot()) {
  const api = createFakeAi(snapshot);
  const hook = renderHook((p: { device: string | null; open: boolean; version: number }) =>
    useConversation(api, p.device, p.open, p.version),
    { initialProps: { device: "thor", open, version: 0 } },
  );
  await waitFor(() => expect(hook.result.current.chat).not.toBeNull());
  return { api, hook };
}

describe("useConversation (DESIGN.md 4.9.9, 3.6)", () => {
  it("attaches to the device and shows its snapshot", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ seq: 2, items: [user(1, "hi")] }));

    expect(api.attaches).toEqual(["thor"]);
    expect(hook.result.current.chat?.items).toEqual([user(1, "hi")]);
    expect(hook.result.current.closed).toBe(false);
  });

  it("does not attach without a device", () => {
    const api = createFakeAi();
    const hook = renderHook(() => useConversation(api, null, false, 0));

    expect(api.attaches).toEqual([]);
    expect(hook.result.current.chat).toBeNull();
  });

  it("builds items from the stream, completed twice replaces", async () => {
    const { api, hook } = await mount();

    act(() => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
      api.emit({ type: "item_completed", item: user(1, "ping") });
      api.emit({ type: "item_started", item: assistant(2, "") });
      api.emit({ type: "item_delta", itemId: 2, delta: "po" });
      api.emit({ type: "item_delta", itemId: 2, delta: "ng" });
    });
    expect(hook.result.current.chat?.items).toEqual([user(1, "ping"), assistant(2, "pong")]);
    expect(hook.result.current.running).toBe(true);

    act(() => {
      api.emit({ type: "item_completed", item: assistant(2, "pong!") });
      api.emit({ type: "item_completed", item: assistant(2, "pong!") });
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 900 });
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
    expect(api.attaches).toHaveLength(2);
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

  it("remembers the consent question until it is answered", async () => {
    const { api, hook } = await mount();
    const preview = { text: "x", bytes: 1, truncated: false };

    act(() => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
      api.emit({ type: "need_consent", endpointId: "cloud-1", endpointName: "Cloud", preview });
    });
    expect(hook.result.current.chat?.consent?.endpointName).toBe("Cloud");

    act(() => hook.result.current.consentDone());
    expect(hook.result.current.chat?.consent).toBeNull();
  });
});

describe("a conversation whose connection closed (DESIGN.md 3.6, AC-89)", () => {
  it("stays on screen, read-only, after the Closed event", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "ping"), assistant(2, "pong")] }));

    act(() => api.emit({ type: "closed" }));

    expect(hook.result.current.closed).toBe(true);
    expect(hook.result.current.chat?.items).toHaveLength(2);
    expect(hook.result.current.running).toBe(false);
  });

  it("is read-only as soon as the device has no connection, even before the event comes", async () => {
    const { hook } = await mount(true, blankSnapshot({ items: [user(1, "ping")] }));

    hook.rerender({ device: "thor", open: false, version: 0 });

    expect(hook.result.current.closed).toBe(true);
    expect(hook.result.current.chat?.items).toHaveLength(1);
  });

  it("does not send or start a new chat while closed", async () => {
    const { api, hook } = await mount();
    hook.rerender({ device: "thor", open: false, version: 0 });

    await act(async () => {
      expect(await hook.result.current.send("hi")).toBe(false);
      await hook.result.current.newChat();
    });

    expect(api.calls).toEqual([]);
  });

  it("starts an empty new conversation when a connection opens again, old text gone", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "old question")] }));
    act(() => api.emit({ type: "closed" }));
    hook.rerender({ device: "thor", open: false, version: 0 });
    api.setSnapshot(blankSnapshot({ conversation: "c2", seq: 0, items: [] }));

    hook.rerender({ device: "thor", open: true, version: 0 });

    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("c2"));
    expect(hook.result.current.chat?.items).toEqual([]);
    expect(hook.result.current.closed).toBe(false);
    expect(api.attaches).toHaveLength(2);
  });

  it("ignores late events of the old conversation after the new one is attached", async () => {
    const { api, hook } = await mount(true, blankSnapshot({ items: [user(1, "old")] }));
    hook.rerender({ device: "thor", open: false, version: 0 });
    api.setSnapshot(blankSnapshot({ conversation: "c2" }));
    hook.rerender({ device: "thor", open: true, version: 0 });
    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("c2"));

    act(() => api.emitRaw({ seq: 1, conversation: "c1", type: "item_completed", item: user(7, "ghost") }));

    expect(hook.result.current.chat?.items).toEqual([]);
  });

  it("switches to the other device's conversation when the device changes", async () => {
    const { api, hook } = await mount();
    api.setSnapshot(blankSnapshot({ conversation: "b1", items: [user(1, "board b")] }));

    hook.rerender({ device: "other", open: true, version: 0 });

    await waitFor(() => expect(hook.result.current.chat?.conversation).toBe("b1"));
    expect(api.attaches).toEqual(["thor", "other"]);
  });
});
