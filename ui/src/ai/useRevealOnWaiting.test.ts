import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ApprovalCardData } from "./approval";
import type { ConvKey } from "./api";
import type { ConversationStore, ConversationView } from "./conversationStore";
import { useRevealOnWaiting } from "./useRevealOnWaiting";

// DESIGN.md 3.6 (AC-226): a card or a todo list that needs the person opens a folded sidebar.
// Maintainer 2026-12-09: also fires for conversations on background tabs.

const IDLE = { chat: null, approvals: [] } as unknown as ConversationView;
const WAITING = {
  chat: null,
  approvals: [{ callId: "c1" } as unknown as ApprovalCardData],
} as unknown as ConversationView;
const RUNNING_WITH_TODOS = {
  chat: { phase: "running", todos: [{ id: "t1", content: "check logs", done: false }] },
  approvals: [],
} as unknown as ConversationView;
const RUNNING_NO_TODOS = {
  chat: { phase: "running", todos: [] },
  approvals: [],
} as unknown as ConversationView;
const DONE_WITH_TODOS = {
  chat: { phase: "idle", todos: [{ id: "t1", content: "check logs", done: false }] },
  approvals: [],
} as unknown as ConversationView;

function fakeStore(initial: Record<string, ConversationView>) {
  const views = new Map(Object.entries(initial));
  const listeners = new Set<() => void>();
  const store = {
    get: (key: ConvKey) => views.get(key ?? "") ?? IDLE,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as ConversationStore;
  const set = (key: string, view: ConversationView) => {
    views.set(key, view);
    act(() => listeners.forEach((l) => l()));
  };
  return { store, set };
}

function setup(initial: Record<string, ConversationView>, key: string) {
  const { store, set } = fakeStore(initial);
  const reveal = vi.fn();
  const switchTo = vi.fn();
  const allKeys = Object.keys(initial) as ConvKey[];
  const hook = renderHook(
    ({ shown }) => useRevealOnWaiting(store, shown, allKeys, reveal, switchTo),
    { initialProps: { shown: key as ConvKey } },
  );
  return { hook, set, reveal, switchTo };
}

describe("useRevealOnWaiting", () => {
  it("opens the sidebar when the shown conversation starts to wait", () => {
    const { set, reveal } = setup({ a: IDLE }, "a");
    expect(reveal).not.toHaveBeenCalled();
    set("a", WAITING);
    expect(reveal).toHaveBeenCalledTimes(1);
  });

  it("opens it at once when the conversation is already waiting as it is shown", () => {
    const { reveal } = setup({ a: WAITING }, "a");
    expect(reveal).toHaveBeenCalledTimes(1);
  });

  it("does not open it again in the same wait, so a fold by the person stays", () => {
    const { set, reveal } = setup({ a: WAITING }, "a");
    set("a", { chat: null, approvals: [{ callId: "c1" }, { callId: "c2" }] } as unknown as ConversationView);
    expect(reveal).toHaveBeenCalledTimes(1);
  });

  it("opens it again when a new wait starts after the first ended", () => {
    const { set, reveal } = setup({ a: WAITING }, "a");
    set("a", IDLE);
    set("a", WAITING);
    expect(reveal).toHaveBeenCalledTimes(2);
  });

  it("opens it when the person switches to a conversation that is waiting", () => {
    const { hook, reveal, switchTo } = setup({ a: IDLE, b: WAITING }, "a");
    // b is not shown, but it is waiting, so reveal fires and switchTo is called.
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(switchTo).toHaveBeenCalledWith("b");
    // Now the person switches to b (or the switchTo did it): reveal fires again
    // because shownKey changed and the effect re-evaluates.
    hook.rerender({ shown: "b" });
    expect(reveal).toHaveBeenCalledTimes(2);
  });

  // Maintainer 2026-12-09: a background tab's approval card must also open the sidebar.
  it("reveals and switches when a background conversation starts to wait", () => {
    const { set, reveal, switchTo } = setup({ a: IDLE, b: IDLE }, "a");
    set("b", WAITING);
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(switchTo).toHaveBeenCalledWith("b");
  });

  it("does not switch when the shown conversation itself is waiting", () => {
    const { set, reveal, switchTo } = setup({ a: IDLE }, "a");
    set("a", WAITING);
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(switchTo).not.toHaveBeenCalled();
  });

  // Todos: the TodoList lives in the sidebar, so a running turn that gets todos reveals it.
  it("opens the sidebar when a running turn gets todos", () => {
    const { set, reveal } = setup({ a: RUNNING_NO_TODOS }, "a");
    expect(reveal).not.toHaveBeenCalled();
    set("a", RUNNING_WITH_TODOS);
    expect(reveal).toHaveBeenCalledTimes(1);
  });

  it("does not open the sidebar for old todos on a finished turn", () => {
    const { reveal } = setup({ a: DONE_WITH_TODOS }, "a");
    expect(reveal).not.toHaveBeenCalled();
  });

  it("does not open the sidebar when switching to a tab with old todos from a finished turn", () => {
    const { hook, reveal } = setup({ a: IDLE, b: DONE_WITH_TODOS }, "a");
    hook.rerender({ shown: "b" });
    expect(reveal).not.toHaveBeenCalled();
  });

  it("opens the sidebar when switching to a tab with a running turn that has todos", () => {
    const { hook, reveal, switchTo } = setup({ a: IDLE, b: RUNNING_WITH_TODOS }, "a");
    // b has todos and is running, reveal fires immediately (background check).
    expect(reveal).toHaveBeenCalledTimes(1);
    expect(switchTo).toHaveBeenCalledWith("b");
    hook.rerender({ shown: "b" });
    // Re-fires because shownKey changed.
    expect(reveal).toHaveBeenCalledTimes(2);
  });
});
