import { describe, expect, it, vi } from "vitest";

import type { ResumeFailure } from "./api";
import type { ConversationStore } from "./conversationStore";
import { reopenChat } from "./reopenChat";

// T172, AC-214: the timeline's "go to conversation" for a conversation that is not open. The
// conversation goes into a NEW chat of the tab, so the chat the person is reading is not
// overwritten; a refused resume closes the new chat again.

function fakeStore(over: Partial<ConversationStore> = {}) {
  const calls: string[] = [];
  const store = {
    openChat: vi.fn(async () => {
      calls.push("open");
      return 3;
    }),
    closeChat: vi.fn(async () => {
      calls.push("close");
    }),
    switchChat: vi.fn(() => {
      calls.push("switch");
    }),
    ...over,
  } as unknown as ConversationStore;
  return { store, calls };
}

describe("reopenChat", () => {
  it("opens a new chat, resumes the conversation into it and stays on it", async () => {
    const { store, calls } = fakeStore();
    const resume = vi.fn(async () => {
      calls.push("resume");
    });
    const result = await reopenChat(store, resume, "ssh:thor", "c1");
    expect(result).toEqual({ ok: true, handle: 3 });
    expect(calls).toEqual(["open", "resume"]);
    expect(resume).toHaveBeenCalledWith("ssh:thor", "c1");
  });

  it("closes the new chat again and reports why when the resume is refused", async () => {
    const { store, calls } = fakeStore();
    const failure: ResumeFailure = { kind: "in_use" };
    const resume = vi.fn(async () => {
      calls.push("resume");
      throw failure;
    });
    const result = await reopenChat(store, resume, "ssh:thor", "c1");
    expect(result).toEqual({ ok: false, failure });
    expect(calls).toEqual(["open", "resume", "close"]);
    expect(store.closeChat).toHaveBeenCalledWith("ssh:thor", 3);
  });

  it("reports a tab that is full or gone without trying to resume", async () => {
    const { store } = fakeStore({
      openChat: vi.fn(async () => {
        throw new Error("tab_full");
      }),
    });
    const resume = vi.fn();
    const result = await reopenChat(store, resume, "ssh:thor", "c1");
    expect(result).toEqual({ ok: false, failure: { kind: "unknown_connection" } });
    expect(resume).not.toHaveBeenCalled();
  });

  it("reports any other error of the resume as unreadable", async () => {
    const { store } = fakeStore();
    const result = await reopenChat(store, vi.fn().mockRejectedValue(new Error("x")), "ssh:thor", "c1");
    expect(result).toEqual({ ok: false, failure: { kind: "unreadable" } });
    expect(store.closeChat).toHaveBeenCalled();
  });
});
