import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { ApprovalCardData } from "./approval";
import type { ConvKey } from "./api";
import type { ConversationStore, ConversationView } from "./conversationStore";
import { useRevealOnWaiting } from "./useRevealOnWaiting";

// DESIGN.md 3.6 (AC-226): a card or a todo list that needs the person opens a folded sidebar.

const IDLE = { chat: null, approvals: [] } as unknown as ConversationView;
const WAITING = {
  chat: null,
  approvals: [{ callId: "c1" } as unknown as ApprovalCardData],
} as unknown as ConversationView;
// A running turn that just got todos (update_todos tool call).
const RUNNING_WITH_TODOS = {
  chat: { phase: "running", todos: [{ id: "t1", content: "check logs", done: false }] },
  approvals: [],
} as unknown as ConversationView;
// A running turn without todos.
const RUNNING_NO_TODOS = {
  chat: { phase: "running", todos: [] },
  approvals: [],
} as unknown as ConversationView;
// A finished turn with old todos — should NOT trigger a reveal.
const DONE_WITH_TODOS = {
  chat: { phase: "idle", todos: [{ id: "t1", content: "check logs", done: false }] },
  approvals: [],
} as unknown as ConversationView;

/** Only what the hook reads of the store: a view per key and a way to hear about changes. */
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
  const hook = renderHook(({ shown }) => useRevealOnWaiting(store, shown, reveal), {
    initialProps: { shown: key as ConvKey },
  });
  return { hook, set, reveal };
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
    // A second card in the same wait, or any other change of the view, is not a new wait.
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
    const { hook, reveal } = setup({ a: IDLE, b: WAITING }, "a");
    expect(reveal).not.toHaveBeenCalled();
    hook.rerender({ shown: "b" });
    expect(reveal).toHaveBeenCalledTimes(1);
  });

  it("leaves the sidebar alone when a conversation that is not shown starts to wait", () => {
    const { set, reveal } = setup({ a: IDLE, b: IDLE }, "a");
    set("b", WAITING);
    expect(reveal).not.toHaveBeenCalled();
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
    const { hook, reveal } = setup({ a: IDLE, b: RUNNING_WITH_TODOS }, "a");
    expect(reveal).not.toHaveBeenCalled();
    hook.rerender({ shown: "b" });
    expect(reveal).toHaveBeenCalledTimes(1);
  });
});
