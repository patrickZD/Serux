import { describe, expect, it } from "vitest";

import { findChat } from "./findChat";
import type { ConversationStore } from "./conversationStore";

/** Only the three store methods `findChat` reads. */
function fakeStore(chats: Record<string, Record<number, string | null>>): ConversationStore {
  return {
    chatHandles: (key: string) => Object.keys(chats[key] ?? {}).map(Number),
    getChat: (key: string, handle: number) => ({
      chat: { conversation: chats[key]?.[handle] ?? null },
    }),
  } as unknown as ConversationStore;
}

describe("findChat (T172, AC-214)", () => {
  it("finds the key and handle of a conversation in any open tab", () => {
    const store = fakeStore({ a: { 1: "c1" }, b: { 2: "c2", 3: "c3" } });
    expect(findChat(store, ["a", "b"], "c3")).toEqual({ key: "b", handle: 3 });
  });

  it("returns null when no open chat holds the conversation", () => {
    const store = fakeStore({ a: { 1: "c1" } });
    expect(findChat(store, ["a"], "gone")).toBeNull();
  });

  it("skips chats that have no snapshot yet", () => {
    const store = fakeStore({ a: { 1: null } });
    expect(findChat(store, ["a"], "c1")).toBeNull();
  });
});
