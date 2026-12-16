import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { QueuedMessage } from "./api";
import type { ReferenceCard } from "./references";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { useConversation } from "./useConversation";

afterEach(cleanup);

const queued = (id: number, text: string): QueuedMessage => ({ id, text, refs: [] });

async function running() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ phase: "streaming", seq: 1 }), "A");
  const store = createConversationStore(api);
  const hook = renderHook(() => useConversation(api, "thor", true, 0, { key: "A", store }));
  return { api, hook };
}

// DESIGN.md 4.9.17 (d), AC-222: plain text typed while a turn runs is queued, not refused.
describe("typing while a turn runs", () => {
  it("queues a plain message instead of sending it", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    let taken = false;
    await act(async () => {
      taken = await hook.result.current.send("also check the clock");
    });
    expect(taken).toBe(true);
    expect(api.enqueued).toEqual([{ key: "A", text: "also check the clock" }]);
    expect(api.sentKeys).toEqual([]);
  });

  it("sends a Skill message as before, which the backend refuses as busy", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    await act(async () => {
      await hook.result.current.send("go", [], false, [], "flash-check");
    });
    expect(api.enqueued).toEqual([]);
    expect(api.sentSkills).toEqual(["flash-check"]);
  });

  it("sends it as usual when the turn ended meanwhile", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    api.failNext("not_running", "A");
    let taken = false;
    await act(async () => {
      taken = await hook.result.current.send("late");
    });
    expect(taken).toBe(true);
    expect(api.sentKeys).toEqual(["A"]);
  });

  it("lists what waits and takes a message back", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    await act(async () => {
      api.emit({ type: "queue_changed", queued: [queued(1, "a"), queued(2, "b")], returned: [] }, "A");
      await Promise.resolve();
    });
    expect(hook.result.current.chat?.queued.map((q) => q.text)).toEqual(["a", "b"]);
    await act(async () => {
      await hook.result.current.unqueue(2);
    });
    expect(api.calls).toContain("unqueue:2");
  });

  it("puts the text of a returned message back into the box, and keeps what was typed", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    act(() => hook.result.current.setDraft("typed since"));
    await act(async () => {
      api.emit({ type: "queue_changed", queued: [], returned: [queued(1, "one"), queued(2, "two")] }, "A");
      await Promise.resolve();
    });
    expect(hook.result.current.draft).toBe("one\ntwo\ntyped since");
  });

  const card = (id: string): ReferenceCard => ({
    id,
    deviceName: "Thor",
    deviceId: "thor",
    connection: "com:n60",
    fromLine: 3,
    count: 2,
    fromTime: "",
    toTime: "",
    bytes: 4,
    lines: ["a", "b"],
    firstRow: "a",
  });

  it("brings back the cards a queued message carried, with its words", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    const quoted = card("k1");
    act(() => hook.result.current.setReferences([quoted]));
    await act(async () => {
      await hook.result.current.send("look at this", [{ device: "thor", connection: "com:n60", fromLine: 3, count: 2 }]);
    });
    // The window clears the cards when the send is taken; the backend then hands the message back.
    act(() => hook.result.current.setReferences([]));
    await act(async () => {
      api.emit(
        {
          type: "queue_changed",
          queued: [],
          returned: [{ id: 1, text: "look at this", refs: [{ device: "thor", connection: "com:n60", fromLine: 3, count: 2 }] }],
        },
        "A",
      );
      await Promise.resolve();
    });
    expect(hook.result.current.draft).toBe("look at this");
    expect(hook.result.current.references).toEqual([quoted]);
  });

  it("brings back no card for a message that had none", async () => {
    const { api, hook } = await running();
    await waitFor(() => expect(hook.result.current.running).toBe(true));
    await act(async () => {
      await hook.result.current.send("plain");
    });
    await act(async () => {
      api.emit({ type: "queue_changed", queued: [], returned: [queued(1, "plain")] }, "A");
      await Promise.resolve();
    });
    expect(hook.result.current.references).toEqual([]);
  });
});
