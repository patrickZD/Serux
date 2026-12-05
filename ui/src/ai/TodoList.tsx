import { useTranslation } from "react-i18next";

import type { TodoItem } from "./api";

/**
 * The task list the model keeps with `update_todos` (DESIGN.md 4.9.17 (e), AC-223). The text
 * comes from the model and is drawn as text (RL-15). Draws nothing for an empty list.
 */
export function TodoList({ todos }: { todos: readonly TodoItem[] }) {
  const { t } = useTranslation();
  if (todos.length === 0) {
    return null;
  }
  const done = todos.filter((x) => x.status === "completed").length;
  return (
    <section className="srx-ai__todos" aria-label={t("ai.todos.title")}>
      <header className="srx-ai__todos-head">
        <span>{t("ai.todos.title")}</span>
        <span className="srx-ai__todos-count">{`${done}/${todos.length}`}</span>
      </header>
      <ul className="srx-ai__todos-list">
        {todos.map((todo) => (
          <li
            key={todo.id}
            className="srx-ai__todo"
            data-status={todo.status}
            aria-current={todo.status === "in_progress" ? "step" : undefined}
            title={t(`ai.todos.${todo.status}`)}
          >
            <span className="srx-ai__todo-mark" aria-hidden="true" />
            <span className="srx-ai__todo-text">{todo.content}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
