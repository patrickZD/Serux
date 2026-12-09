import { useEffect, useRef, useSyncExternalStore } from "react";

import type { ConvKey } from "./api";
import { isRunning } from "./chatState";
import { conversationMark, type ConversationStore } from "./conversationStore";

/**
 * Opens the folded sidebar when ANY conversation needs the person to look at it
 * (DESIGN.md 3.6, AC-226): an approval card, a question, or a todo list that
 * just appeared. The approve button and the TodoList live in the sidebar only,
 * so a folded sidebar hides them.
 *
 * It fires when any conversation starts to need attention, not only the shown
 * one (maintainer 2026-12-09: the sidebar collapsed while an approval card
 * waited on a background tab). `switchTo` is called with the key of the first
 * conversation that needs attention, so the person sees its card right away.
 *
 * "Needs attention" means:
 * - an approval card, a question or a "please act" card is waiting, OR
 * - a running turn has a non-empty todo list (the model just called update_todos).
 *
 * Todos are gated on `running` so that switching to a tab with old todos from
 * a finished turn does not re-reveal; the boolean resets when the turn ends.
 */
export function useRevealOnWaiting(
  store: ConversationStore,
  shownKey: ConvKey,
  allKeys: readonly ConvKey[],
  reveal: () => void,
  switchTo?: (key: ConvKey) => void,
): void {
  // Check the shown key first, then all other keys.
  const waitingKey = useSyncExternalStore(store.subscribe, () => {
    // The shown conversation takes priority.
    if (shownKey !== null && needsAttention(store, shownKey)) return shownKey;
    // Any other conversation with a waiting card.
    for (const k of allKeys) {
      if (k !== shownKey && k !== null && needsAttention(store, k)) return k;
    }
    return null;
  });
  const revealRef = useRef(reveal);
  revealRef.current = reveal;
  const switchRef = useRef(switchTo);
  switchRef.current = switchTo;
  useEffect(() => {
    if (waitingKey !== null) {
      revealRef.current();
      // Switch to the tab that needs attention if it is not the shown one.
      if (waitingKey !== shownKey && switchRef.current !== undefined) {
        switchRef.current(waitingKey);
      }
    }
  }, [waitingKey, shownKey]);
}

function needsAttention(store: ConversationStore, key: ConvKey): boolean {
  const view = store.get(key);
  if (conversationMark(view) === "waiting") return true;
  const chat = view.chat;
  if (chat !== null && isRunning(chat) && chat.todos.length > 0) return true;
  return false;
}
