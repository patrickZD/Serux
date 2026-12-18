// Tests for multi-chat per tab (T175, DESIGN.md §3.6.2).
// Store group tracking, ChatTabs rendering, and the interaction between them.
import { waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { createConversationStore } from "./conversationStore";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

describe("ConversationStore multi-chat groups", () => {
  it("tracks the first chat as handle 0 after ensure", () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");
    expect(store.chatHandles("A")).toEqual([0]);
    expect(store.currentChat("A")).toBe(0);
    store.dispose();
  });

  it("returns empty handles for the general conversation", () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure(null);
    expect(store.chatHandles(null)).toEqual([]);
    expect(store.currentChat(null)).toBeNull();
    store.dispose();
  });

  it("openChat adds a handle and switches to it", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");

    const h = await store.openChat("A");
    expect(h).toBeGreaterThan(0);
    expect(store.chatHandles("A")).toEqual([0, h]);
    expect(store.currentChat("A")).toBe(h);
    store.dispose();
  });

  // Maintainer 2026-12-16: after a window reload the backend still held a chat that had a
  // conversation open, the window drew one tab, and resuming that conversation was refused as
  // "open in another tab". The window must take its list of chats from the backend.
  it("syncChats brings back the chats the backend still holds, in order, and the current one", async () => {
    const api = createFakeAi();
    api.openChatsOf("A", { handles: [0, 3, 5], current: 3 });
    const store = createConversationStore(api);
    store.ensure("A");
    expect(store.chatHandles("A")).toEqual([0]);

    await store.syncChats("A");

    expect(store.chatHandles("A")).toEqual([0, 3, 5]);
    expect(store.currentChat("A")).toBe(3);
    store.dispose();
  });

  // Maintainer 2026-12-16: a conversation resumed from the history did not show. A chat other
  // than the tab's first was attached without its handle, so the backend answered with the tab's
  // current chat and the window drew the wrong one.
  it("attaches each chat of a tab by its own handle once the backend's list is known", async () => {
    const api = createFakeAi();
    api.openChatsOf("A", { handles: [0, 3], current: 3 });
    const store = createConversationStore(api);
    store.ensure("A");

    await store.syncChats("A");

    expect(api.attachedChats).toEqual([undefined, 0, 3]);
    store.dispose();
  });

  it("syncChats leaves the list alone when the backend has none, or cannot be asked", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");
    await store.syncChats("A");
    expect(store.chatHandles("A")).toEqual([0]);

    api.openChatsOf("A", "fail");
    await store.syncChats("A");
    expect(store.chatHandles("A")).toEqual([0]);
    store.dispose();
  });

  it("syncChats follows the backend when the first chat is gone there", async () => {
    const api = createFakeAi();
    api.openChatsOf("A", { handles: [2, 4], current: 4 });
    const store = createConversationStore(api);
    store.ensure("A");

    await store.syncChats("A");

    expect(store.chatHandles("A")).toEqual([2, 4]);
    expect(store.currentChat("A")).toBe(4);
    store.dispose();
  });

  it("a tab brought back by syncChats can be closed like any other", async () => {
    const api = createFakeAi();
    api.openChatsOf("A", { handles: [0, 3], current: 3 });
    const store = createConversationStore(api);
    store.ensure("A");
    await store.syncChats("A");

    await store.closeChat("A", 3);

    expect(api.calls).toContain("closeChat:3");
    expect(store.chatHandles("A")).toEqual([0]);
    expect(store.currentChat("A")).toBe(0);
    store.dispose();
  });

  // Maintainer 2026-12-10: clicking the old chat tab did nothing, the panel was not told.
  it("switchChat and closeChat tell the listeners, so the panel draws the other chat", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");
    const h = await store.openChat("A");
    let heard = 0;
    store.subscribe(() => {
      heard += 1;
    });

    store.switchChat("A", 0);
    expect(heard).toBeGreaterThan(0);
    const afterSwitch = heard;
    await store.closeChat("A", 0);
    expect(heard).toBeGreaterThan(afterSwitch);
    expect(store.currentChat("A")).toBe(h);
    store.dispose();
  });

  it("switchChat changes the current handle", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");

    const h = await store.openChat("A");
    store.switchChat("A", 0);
    expect(store.currentChat("A")).toBe(0);
    store.switchChat("A", h);
    expect(store.currentChat("A")).toBe(h);
    store.dispose();
  });

  it("closeChat removes the handle and falls back to nearest", async () => {
    const api = createFakeAi();
    // Chats with a message are not reused as "empty" by openChat.
    api.setSnapshot(blankSnapshot({ conversation: "c0", seq: 1, items: [user(1, "m0")] }), "A");
    api.setSnapshot(blankSnapshot({ conversation: "c1", seq: 1, items: [user(1, "m1")] }), "A\u00001");
    const store = createConversationStore(api);
    store.ensure("A");
    await waitFor(() => expect(store.get("A").chat).not.toBeNull());

    const h1 = await store.openChat("A");
    await waitFor(() => expect(store.get("A").chat).not.toBeNull());
    const h2 = await store.openChat("A");
    // Current is h2. Close h2, should fall back.
    await store.closeChat("A", h2);
    expect(store.chatHandles("A")).toEqual([0, h1]);
    expect(store.currentChat("A")).toBe(h1);
    store.dispose();
  });

  it("closing the last chat re-creates handle 0", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");

    const h = await store.openChat("A");
    // Close both.
    await store.closeChat("A", h);
    await store.closeChat("A", 0);
    // Should have handle 0 again.
    expect(store.chatHandles("A")).toEqual([0]);
    expect(store.currentChat("A")).toBe(0);
    store.dispose();
  });

  it("get returns the current chat's view", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "hello from first")] }), "A");
    const store = createConversationStore(api);
    store.ensure("A");

    // Wait for the snapshot to arrive.
    await waitFor(() => expect(store.get("A").chat).not.toBeNull());
    expect(store.get("A").chat?.items.some((x) => x.kind === "user" && x.text === "hello from first")).toBe(true);
    store.dispose();
  });

  it("getChat returns a specific chat's view", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "first chat")] }), "A");
    const store = createConversationStore(api);
    store.ensure("A");

    await waitFor(() => expect(store.get("A").chat).not.toBeNull());
    // getChat(A, 0) should be the same as get(A) when current is 0.
    const view0 = store.getChat("A", 0);
    expect(view0.chat?.items.some((x) => x.kind === "user" && x.text === "first chat")).toBe(true);
    store.dispose();
  });

  it("close releases all chats of a key", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure("A");

    await store.openChat("A");
    await store.close("A");
    // After close, the group is gone.
    expect(store.chatHandles("A")).toEqual([]);
    store.dispose();
  });

  it("rejects openChat on the general conversation", async () => {
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure(null);
    await expect(store.openChat(null)).rejects.toThrow("general conversation has no multi-chat");
    store.dispose();
  });
});

describe("ConversationStore multi-chat: the window and the backend agree (DESIGN.md 3.6.2)", () => {
  async function withMessage(key: string) {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "hello")] }), key);
    const store = createConversationStore(api);
    store.ensure(key);
    await waitFor(() => expect(store.get(key).chat).not.toBeNull());
    return { api, store };
  }

  it("the limit is 5 and a sixth chat is refused without asking the backend", async () => {
    const { api, store } = await withMessage("A");
    // Each new chat is empty, so give it a message by hand to stop the empty-chat reuse.
    for (let n = 1; n < 5; n += 1) {
      const h = await store.openChat("A");
      api.setSnapshot(blankSnapshot({ conversation: `c${n}`, seq: 1, items: [user(1, `m${n}`)] }), `A\0${h}`);
      store.patch("A", { opError: null });
    }
    expect(store.chatHandles("A")).toHaveLength(5);
    const before = api.calls.filter((c) => c === "openChat").length;
    await expect(store.openChat("A")).rejects.toThrow();
    expect(api.calls.filter((c) => c === "openChat").length).toBe(before);
    store.dispose();
  });

  it("opening a chat while the current one is still empty stays on it", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [] }), "A");
    const store = createConversationStore(api);
    store.ensure("A");
    await waitFor(() => expect(store.get("A").chat).not.toBeNull());

    const h = await store.openChat("A");

    expect(h).toBe(0);
    expect(store.chatHandles("A")).toEqual([0]);
    expect(api.calls).not.toContain("openChat");
    store.dispose();
  });

  it("opening a chat tells the listeners so the panel draws the new tab", async () => {
    const { store } = await withMessage("A");
    let heard = 0;
    const off = store.subscribe(() => {
      heard += 1;
    });

    await store.openChat("A");

    expect(heard).toBeGreaterThan(0);
    off();
    store.dispose();
  });

  it("switching tells the backend which chat is now current", async () => {
    const { api, store } = await withMessage("A");
    const h = await store.openChat("A");

    store.switchChat("A", 0);

    expect(api.calls).toContain("setChat:0");
    expect(store.currentChat("A")).toBe(0);
    store.switchChat("A", h);
    expect(api.calls).toContain(`setChat:${h}`);
    store.dispose();
  });

  it("closing one of several chats closes it in the backend and names the new current one", async () => {
    const { api, store } = await withMessage("A");
    const h = await store.openChat("A");

    await store.closeChat("A", h);

    expect(api.calls).toContain(`closeChat:${h}`);
    expect(api.calls).toContain("setChat:0");
    expect(store.chatHandles("A")).toEqual([0]);
    store.dispose();
  });

  it("closing the only chat clears it in place and keeps the tab", async () => {
    const { api, store } = await withMessage("A");

    await store.closeChat("A", 0);

    expect(api.calls).toContain("new");
    expect(api.calls).not.toContain("closeChat:0");
    expect(store.chatHandles("A")).toEqual([0]);
    store.dispose();
  });
});
