import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { AiEvent, Snapshot, TodoItem } from "./api";
import { applyEvent, emptyChat, fromSnapshot } from "./chatState";
import { TodoList } from "./TodoList";

// DESIGN.md 4.9.17 (e), AC-223: the list is the whole list of the latest update_todos call,
// shown as plain text (RL-15).

const LIST: TodoItem[] = [
  { id: "a", content: "Check link", status: "completed" },
  { id: "b", content: "<img src=x onerror=alert(1)>", status: "in_progress" },
  { id: "c", content: "Report", status: "pending" },
];

beforeEach(async () => {
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

describe("todos in the chat state", () => {
  it("replaces the whole list on todos_changed and clears it with an empty one", () => {
    const base = { ...emptyChat(), conversation: "c1", seq: 1 };
    const event = (todos: TodoItem[]): AiEvent =>
      ({ seq: 2, conversation: "c1", type: "todos_changed", todos }) as AiEvent;
    const set = applyEvent(base, event(LIST));
    expect(set !== "resync" && set.todos).toEqual(LIST);
    const cleared = set === "resync" ? set : applyEvent(set, { ...event([]), seq: 3 } as AiEvent);
    expect(cleared !== "resync" && cleared.todos).toEqual([]);
  });

  it("takes the list from a snapshot, and from an old backend that sends none", () => {
    const snap = { conversation: "c1", seq: 1, phase: "idle", items: [], canRetry: false, endpoint: null,
      contextUsed: 0, contextLimit: 0, queued: [], todos: LIST } as Snapshot;
    expect(fromSnapshot(snap).todos).toEqual(LIST);
    expect(fromSnapshot({ ...snap, todos: undefined }).todos).toEqual([]);
  });
});

describe("TodoList", () => {
  it("shows each task as text with its status and counts the finished ones", () => {
    render(<TodoList todos={LIST} />);
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
    expect(document.querySelector("img")).toBeNull();
    const rows = screen.getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("data-status"))).toEqual(["completed", "in_progress", "pending"]);
    expect(screen.getByText("1/3")).toBeTruthy();
  });

  it("draws nothing for an empty list", () => {
    const { container } = render(<TodoList todos={[]} />);
    expect(container.firstChild).toBeNull();
  });

  // Style D plus A (maintainer 2026-12-05): a card, square boxes, finished tasks struck through,
  // the running one in bold. The moving parts are CSS transitions on `data-status`, so the
  // markup only has to carry the status and mark the running row for screen readers.
  it("marks the running task as the current step and no other", () => {
    render(<TodoList todos={LIST} />);
    const rows = screen.getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("aria-current"))).toEqual([null, "step", null]);
  });

  it("keeps the same row element when a task changes state, so the transition can run", () => {
    const { rerender } = render(<TodoList todos={LIST} />);
    const before = screen.getAllByRole("listitem")[2];
    rerender(<TodoList todos={LIST.map((x) => (x.id === "c" ? { ...x, status: "completed" as const } : x))} />);
    const after = screen.getAllByRole("listitem")[2];
    expect(after).toBe(before);
    expect(after?.getAttribute("data-status")).toBe("completed");
  });

  it("counts the finished tasks in the head and exposes it as progress text", () => {
    render(<TodoList todos={LIST} />);
    expect(screen.getByText("1/3")).toBeTruthy();
  });
});
