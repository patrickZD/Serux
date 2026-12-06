import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { AiEvent, Snapshot, TodoItem } from "./api";
import { applyEvent, emptyChat, fromSnapshot } from "./chatState";
import { TodoList, useTodoOrder } from "./TodoList";

// DESIGN.md 4.9.17 (e), AC-223: the list is the whole list of the latest
// update_todos call, shown as plain text (RL-15).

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
  it("replaces the whole list on todos_changed and clears it", () => {
    const base = { ...emptyChat(), conversation: "c1", seq: 1 };
    const event = (todos: TodoItem[]): AiEvent =>
      ({ seq: 2, conversation: "c1", type: "todos_changed", todos }) as AiEvent;
    const set = applyEvent(base, event(LIST));
    expect(set !== "resync" && set.todos).toEqual(LIST);
    const cleared = set === "resync"
      ? set
      : applyEvent(set, { ...event([]), seq: 3 } as AiEvent);
    expect(cleared !== "resync" && cleared.todos).toEqual([]);
  });

  it("takes the list from a snapshot, and from an old backend", () => {
    const snap = {
      conversation: "c1", seq: 1, phase: "idle", items: [],
      canRetry: false, endpoint: null, contextUsed: 0,
      contextLimit: 0, queued: [], todos: LIST,
    } as Snapshot;
    expect(fromSnapshot(snap).todos).toEqual(LIST);
    expect(fromSnapshot({ ...snap, todos: undefined }).todos).toEqual([]);
  });
});

describe("TodoList", () => {
  it("shows each task as text with its status and counts", () => {
    render(<TodoList todos={LIST} />);
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
    expect(document.querySelector("img")).toBeNull();
    const rows = screen.getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("data-status")))
      .toEqual(["completed", "in_progress", "pending"]);
    expect(screen.getByText("1/3")).toBeTruthy();
  });

  it("draws nothing for an empty list", () => {
    const { container } = render(<TodoList todos={[]} />);
    expect(container.firstChild).toBeNull();
  });

  it("marks the running task as the current step", () => {
    render(<TodoList todos={LIST} />);
    const rows = screen.getAllByRole("listitem");
    expect(rows.map((r) => r.getAttribute("aria-current")))
      .toEqual([null, "step", null]);
  });

  it("keeps the same row element when status changes", () => {
    const { rerender } = render(<TodoList todos={LIST} />);
    const before = screen.getAllByRole("listitem")[2];
    const updated = LIST.map((x) =>
      x.id === "c" ? { ...x, status: "completed" as const } : x,
    );
    rerender(<TodoList todos={updated} />);
    const after = screen.getAllByRole("listitem")[2];
    expect(after).toBe(before);
    expect(after?.getAttribute("data-status")).toBe("completed");
  });

  it("counts the finished tasks in the head", () => {
    render(<TodoList todos={LIST} />);
    expect(screen.getByText("1/3")).toBeTruthy();
  });

  it("does not show action buttons without callbacks", () => {
    render(<TodoList todos={LIST} />);
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("shows execute button on hover for incomplete tasks", () => {
    const onExecute = vi.fn();
    render(<TodoList todos={LIST} onExecute={onExecute} />);
    const rows = screen.getAllByRole("listitem");
    fireEvent.mouseEnter(rows[2]!);
    const btn = screen.getByLabelText("立即执行");
    expect(btn).toBeTruthy();
    fireEvent.click(btn);
    expect(onExecute).toHaveBeenCalledWith(LIST[2]);
  });

  it("hides execute button for completed tasks", () => {
    const onExecute = vi.fn();
    render(<TodoList todos={LIST} onExecute={onExecute} />);
    fireEvent.mouseEnter(screen.getAllByRole("listitem")[0]!);
    expect(screen.queryByLabelText("立即执行")).toBeNull();
  });
  it("shows reorder buttons and calls onReorder", () => {
    const onReorder = vi.fn();
    render(<TodoList todos={LIST} onReorder={onReorder} />);
    fireEvent.mouseEnter(screen.getAllByRole("listitem")[1]!);
    fireEvent.click(screen.getByLabelText("上移"));
    expect(onReorder).toHaveBeenCalledTimes(1);
    const reordered = onReorder.mock.calls[0]![0] as TodoItem[];
    expect(reordered[0]!.id).toBe("b");
    expect(reordered[1]!.id).toBe("a");
  });

  it("hides up on first row and down on last row", () => {
    const onReorder = vi.fn();
    render(<TodoList todos={LIST} onReorder={onReorder} />);
    // Middle row has both.
    fireEvent.mouseEnter(screen.getAllByRole("listitem")[1]!);
    expect(screen.getByLabelText("上移")).toBeTruthy();
    expect(screen.getByLabelText("下移")).toBeTruthy();
    fireEvent.mouseLeave(screen.getAllByRole("listitem")[1]!);
    // Last row has no down.
    fireEvent.mouseEnter(screen.getAllByRole("listitem")[2]!);
    expect(screen.getByLabelText("上移")).toBeTruthy();
    expect(screen.queryByLabelText("下移")).toBeNull();
  });
});

describe("useTodoOrder", () => {
  function Harness({ model }: { model: readonly TodoItem[] }) {
    const { orderedTodos, reorder } = useTodoOrder(model);
    return (
      <div>
        <span data-testid="ids">
          {orderedTodos.map((t) => t.id).join(",")}
        </span>
        <button type="button" onClick={() => reorder([...orderedTodos].reverse())}>
          reverse
        </button>
      </div>
    );
  }

  it("returns model order when user has not reordered", () => {
    render(<Harness model={LIST} />);
    expect(screen.getByTestId("ids").textContent).toBe("a,b,c");
  });

  it("preserves user order when model updates statuses", () => {
    const { rerender } = render(<Harness model={LIST} />);
    fireEvent.click(screen.getByText("reverse"));
    expect(screen.getByTestId("ids").textContent).toBe("c,b,a");
    const updated = LIST.map((x) => ({ ...x, status: "completed" as const }));
    rerender(<Harness model={updated} />);
    expect(screen.getByTestId("ids").textContent).toBe("c,b,a");
  });

  it("appends new items from model at the end", () => {
    const { rerender } = render(<Harness model={LIST} />);
    fireEvent.click(screen.getByText("reverse"));
    const extended = [...LIST, { id: "d", content: "New", status: "pending" as const }];
    rerender(<Harness model={extended} />);
    expect(screen.getByTestId("ids").textContent).toBe("c,b,a,d");
  });

  it("drops removed items from the order", () => {
    const { rerender } = render(<Harness model={LIST} />);
    fireEvent.click(screen.getByText("reverse"));
    const shorter = LIST.filter((t) => t.id !== "b");
    rerender(<Harness model={shorter} />);
    expect(screen.getByTestId("ids").textContent).toBe("c,a");
  });
});
