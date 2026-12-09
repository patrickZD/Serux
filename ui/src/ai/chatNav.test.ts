import { describe, expect, it } from "vitest";

import { chatNav } from "./chatNav";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { createConversationStore } from "./conversationStore";
import type { Item } from "./api";
import { waitFor } from "@testing-library/react";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });

async function threeChats() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "c0", seq: 1, items: [user(1, "m0")] }), "A");
  const store = createConversationStore(api);
  store.ensure("A");
  await waitFor(() => expect(store.get("A").chat).not.toBeNull());
  for (const n of [1, 2]) {
    api.setSnapshot(blankSnapshot({ conversation: `c${n}`, seq: 1, items: [user(1, `m${n}`)] }), "A");
    await store.openChat("A");
    await waitFor(() => expect(store.get("A").chat?.items.length).toBe(1));
  }
  return { api, store };
}

describe("chatNav (ai.chat_next, ai.chat_prev, ai.close_chat)", () => {
  it("steps to the next and the previous chat and wraps around", async () => {
    const { store } = await threeChats();
    const [a, b, c] = store.chatHandles("A") as number[];
    expect(store.currentChat("A")).toBe(c);

    expect(chatNav(store, "A").next()).toBe(true);
    expect(store.currentChat("A")).toBe(a);
    expect(chatNav(store, "A").prev()).toBe(true);
    expect(store.currentChat("A")).toBe(c);
    chatNav(store, "A").prev();
    expect(store.currentChat("A")).toBe(b);
    store.dispose();
  });

  it("closes the current chat", async () => {
    const { store } = await threeChats();
    const before = store.chatHandles("A").length;

    expect(chatNav(store, "A").close()).toBe(true);

    await waitFor(() => expect(store.chatHandles("A").length).toBe(before - 1));
    store.dispose();
  });

  it("does nothing, and lets the key through, without a tab or with a single chat to step through", () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");

    expect(chatNav(store, null).close()).toBe(false);
    expect(chatNav(store, null).next()).toBe(false);
    expect(chatNav(store, "A").next()).toBe(false);
    expect(chatNav(store, "A").prev()).toBe(false);
    store.dispose();
  });
});
