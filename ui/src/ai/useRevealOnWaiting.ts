import { useEffect, useRef, useSyncExternalStore } from "react";

import type { ConvKey } from "./api";
import { isRunning } from "./chatState";
import { conversationMark, type ConversationStore } from "./conversationStore";

/**
 * Opens the folded sidebar when the shown conversation needs the person to look at it
 * (DESIGN.md 3.6, AC-226): an approval card, a question, or a todo list that just appeared.
 * The approve button and the TodoList live in the sidebar only, so a folded sidebar hides them.
 *
 * It fires when the shown conversation starts to need attention and when the person switches
 * to one that does. The effect depends on those two values only, so a fold by the person
 * during the same episode is left alone. Other conversations are not looked at: their tabs
 * carry the dot.
 *
 * "Needs attention" means:
 * - an approval card, a question or a "please act" card is waiting (conversationMark), OR
 * - a running turn has a non-empty todo list (the model just called update_todos).
 *
 * Todos are gated on `running` so that switching to a tab with old todos from a finished
 * turn does not re-reveal; the boolean resets when the turn ends.
 */
export function useRevealOnWaiting(store: ConversationStore, key: ConvKey, reveal: () => void): void {
  const needsReveal = useSyncExternalStore(store.subscribe, () => {
    const view = store.get(key);
    if (conversationMark(view) === "waiting") return true;
    // A running turn that just got todos: the TodoList is only in the sidebar.
    const chat = view.chat;
    if (chat !== null && isRunning(chat) && chat.todos.length > 0) return true;
    return false;
  });
  // Read through a ref so a new callback each render does not count as a new episode.
  const revealRef = useRef(reveal);
  revealRef.current = reveal;
  useEffect(() => {
    if (needsReveal) {
      revealRef.current();
    }
  }, [key, needsReveal]);
}
