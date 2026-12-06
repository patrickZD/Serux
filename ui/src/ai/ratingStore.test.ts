import { describe, expect, it, vi } from "vitest";

import type { Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";

const user = (itemId: number): Item => ({ kind: "user", itemId, text: "q", refs: [] });
const helpful = { state: "not_resolved" as const, tags: ["inaccurate"], keyStep: false, note: "ok" };

async function rig() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 3, items: [user(1)] }), "A");
  api.setSnapshot(blankSnapshot({ conversation: "cb", seq: 3, items: [user(1)] }), "B");
  const store = createConversationStore(api);
  store.ensure("A");
  store.ensure("B");
  await vi.waitFor(() => {
    expect(store.get("A").chat).not.toBeNull();
    expect(store.get("B").chat).not.toBeNull();
  });
  return { api, store };
}

describe("the ratings of a tab (T160)", () => {
  it("rating_shows_the_choice_at_once_and_sends_it_with_the_tab_key", async () => {
    const { api, store } = await rig();

    const done = store.rate("A", 4, helpful);

    expect(store.get("A").ratings[4]).toEqual(helpful);
    expect(await done).toBe(true);
    expect(api.keyedCalls).toContainEqual({ key: "A", call: "feedback:4:not_resolved:false:inaccurate:ok" });
    expect(store.get("B").ratings).toEqual({});
  });

  it("rating_taken_back_leaves_no_entry", async () => {
    const { store } = await rig();
    await store.rate("A", 4, helpful);

    await store.rate("A", 4, { state: "none", tags: [], keyStep: false, note: "" });

    expect(store.get("A").ratings).toEqual({});
  });

  it("rating_that_the_backend_did_not_store_shows_what_the_backend_holds", async () => {
    const { api, store } = await rig();
    await store.rate("A", 4, helpful);
    api.failNext("unknown", "A");

    const ok = await store.rate("A", 4, { state: "off_topic", tags: [], keyStep: false, note: "" });

    expect(ok).toBe(false);
    await vi.waitFor(() => expect(store.get("A").ratings[4]).toEqual(helpful));
  });

  it("rating_changes_of_one_tab_are_sent_in_the_order_they_were_made", async () => {
    const { api, store } = await rig();

    const first = store.rate("A", 4, { state: "resolved_full", tags: [], keyStep: false, note: "" });
    const second = store.rate("A", 4, helpful);
    await Promise.all([first, second]);

    const sent = api.keyedCalls.filter((c) => c.call.startsWith("feedback:")).map((c) => c.call);
    expect(sent).toEqual(["feedback:4:resolved_full:false::", "feedback:4:not_resolved:false:inaccurate:ok"]);
  });

  it("ratings_the_backend_holds_are_read_when_a_tab_attaches", async () => {
    const api = createFakeAi();
    await api.feedback("A", 4, helpful);
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 3, items: [user(1)] }), "A");
    const store = createConversationStore(api);

    store.ensure("A");

    await vi.waitFor(() => expect(store.get("A").ratings[4]).toEqual(helpful));
  });

  it("ratings_of_a_conversation_that_was_replaced_are_read_again", async () => {
    const { api, store } = await rig();
    await store.rate("A", 4, helpful);
    await api.feedback("A", 9, helpful);

    api.emit({ type: "conversation_changed", id: "cz" }, "A");

    await vi.waitFor(() => expect(store.get("A").ratings[9]).toEqual(helpful));
  });
});
