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
    const store = createConversationStore(api);
    store.ensure("A");

    const h1 = await store.openChat("A");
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
