import type { ConvKey } from "./api";
import type { ConversationStore } from "./conversationStore";

/**
 * The keyboard side of the chat tabs of one terminal tab (DESIGN.md 3.6.2): `ai.chat_next`,
 * `ai.chat_prev` and `ai.close_chat`. Each returns whether it did something, so a key with
 * nothing to do (no tab, one chat to step through) is not swallowed.
 */
export function chatNav(store: ConversationStore, key: ConvKey) {
  const step = (by: 1 | -1): boolean => {
    if (key === null) {
      return false;
    }
    const handles = store.chatHandles(key);
    const at = handles.findIndex((h) => h === store.currentChat(key));
    if (handles.length < 2 || at === -1) {
      return false;
    }
    const target = handles[(at + by + handles.length) % handles.length];
    if (target === undefined) {
      return false;
    }
    store.switchChat(key, target);
    return true;
  };
  return {
    next: () => step(1),
    prev: () => step(-1),
    close: (): boolean => {
      const current = key === null ? null : store.currentChat(key);
      if (key === null || current === null) {
        return false;
      }
      void store.closeChat(key, current);
      return true;
    },
  };
}
