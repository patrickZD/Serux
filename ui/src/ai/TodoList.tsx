import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";

import { Icon } from "../theme/Icon";
import type { TodoItem } from "./api";

export interface TodoListProps {
  todos: readonly TodoItem[];
  /** When set, each pending/in_progress item shows an execute button. */
  onExecute?: (todo: TodoItem) => void;
  /** When set, up/down arrows appear for reordering. */
  onReorder?: (todos: readonly TodoItem[]) => void;
}

/**
 * The task list the model keeps with `update_todos` (DESIGN.md 4.9.17 (e), AC-223). The text
 * comes from the model and is drawn as text (RL-15). Draws nothing for an empty list.
 */
export function TodoList({ todos, onExecute, onReorder }: TodoListProps) {
  const { t } = useTranslation();
  if (todos.length === 0) {
    return null;
  }
  const done = todos.filter((x) => x.status === "completed").length;
  const interactive = onExecute !== undefined || onReorder !== undefined;
  return (
    <section className="srx-ai__todos" aria-label={t("ai.todos.title")}>
      <header className="srx-ai__todos-head">
        <span>{t("ai.todos.title")}</span>
        <span className="srx-ai__todos-count">{`${done}/${todos.length}`}</span>
      </header>
      <ul className="srx-ai__todos-list">
        {todos.map((todo, idx) => (
          <TodoRow
            key={todo.id}
            todo={todo}
            index={idx}
            total={todos.length}
            interactive={interactive}
            onExecute={onExecute}
            onMoveUp={onReorder ? () => onReorder(swap(todos, idx, idx - 1)) : undefined}
            onMoveDown={onReorder ? () => onReorder(swap(todos, idx, idx + 1)) : undefined}
          />
        ))}
      </ul>
    </section>
  );
}

/* -- helpers -- */

/** Swap two indices and return a new array; no-op when out of bounds. */
function swap(list: readonly TodoItem[], a: number, b: number): readonly TodoItem[] {
  if (b < 0 || b >= list.length) return list;
  const next = [...list];
  const itemA = next[a] as TodoItem;
  const itemB = next[b] as TodoItem;
  next[a] = itemB;
  next[b] = itemA;
  return next;
}

/** Whether the todo can be executed (not yet finished). */
function canExecute(todo: TodoItem): boolean {
  return todo.status !== "completed";
}

interface TodoRowProps {
  todo: TodoItem;
  index: number;
  total: number;
  interactive: boolean;
  onExecute?: (todo: TodoItem) => void;
  onMoveUp?: () => void;
  onMoveDown?: () => void;
}

function TodoRow({ todo, index, total, interactive, onExecute, onMoveUp, onMoveDown }: TodoRowProps) {
  const { t } = useTranslation();
  const [hovered, setHovered] = useState(false);
  const showActions = interactive && hovered && canExecute(todo);
  return (
    <li
      className="srx-ai__todo"
      data-status={todo.status}
      data-interactive={interactive || undefined}
      aria-current={todo.status === "in_progress" ? "step" : undefined}
      title={t(`ai.todos.${todo.status}`)}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      <span className="srx-ai__todo-mark" aria-hidden="true" />
      <span className="srx-ai__todo-text">{todo.content}</span>
      {showActions && (
        <span className="srx-ai__todo-actions">
          {onMoveUp && index > 0 && (
            <button
              type="button"
              className="srx-ai__todo-btn"
              aria-label={t("ai.todos.moveUp")}
              onClick={onMoveUp}
            >
              <Icon name="chevronUp" size={12} />
            </button>
          )}
          {onMoveDown && index < total - 1 && (
            <button
              type="button"
              className="srx-ai__todo-btn"
              aria-label={t("ai.todos.moveDown")}
              onClick={onMoveDown}
            >
              <Icon name="chevronDown" size={12} />
            </button>
          )}
          {onExecute && (
            <button
              type="button"
              className="srx-ai__todo-btn srx-ai__todo-btn--exec"
              aria-label={t("ai.todos.execute")}
              onClick={() => onExecute(todo)}
            >
              <Icon name="play" size={12} />
            </button>
          )}
        </span>
      )}
    </li>
  );
}

/**
 * Hook that keeps user-reordered todos in sync with the model's list. The model
 * replaces the full list on every `update_todos`; this reconciles: items the model
 * still sends keep the user's order; new items land at the bottom; removed items
 * are dropped. The user's reorder is a display preference, not sent to the backend.
 */
export function useTodoOrder(modelTodos: readonly TodoItem[]): {
  orderedTodos: readonly TodoItem[];
  reorder: (next: readonly TodoItem[]) => void;
} {
  const [userOrder, setUserOrder] = useState<readonly string[] | null>(null);

  const reconcile = useCallback(
    (model: readonly TodoItem[], order: readonly string[] | null): readonly TodoItem[] => {
      if (order === null || model.length === 0) return model;
      const byId = new Map(model.map((t) => [t.id, t]));
      // Keep user order for items that still exist; append new ones at the end.
      const ordered: TodoItem[] = [];
      for (const id of order) {
        const item = byId.get(id);
        if (item) {
          ordered.push(item);
          byId.delete(id);
        }
      }
      for (const item of byId.values()) {
        ordered.push(item);
      }
      return ordered;
    },
    [],
  );

  const orderedTodos = reconcile(modelTodos, userOrder);

  const reorder = useCallback((next: readonly TodoItem[]) => {
    setUserOrder(next.map((t) => t.id));
  }, []);

  return { orderedTodos, reorder };
}
