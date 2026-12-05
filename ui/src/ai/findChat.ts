/**
 * Finds the open chat that holds a conversation, for the timeline tab's "go to conversation"
 * (T172, AC-214). The audit only knows the conversation id; the window keys chats by tab key
 * and a numeric handle (T173), so every open chat of every given tab is checked.
 */

import type { ConversationStore } from "./conversationStore";

export interface ChatLocation {
  key: string;
  handle: number;
}

export function findChat(
  store: ConversationStore,
  keys: readonly string[],
  conversationId: string,
): ChatLocation | null {
  for (const key of keys) {
    for (const handle of store.chatHandles(key)) {
      if (store.getChat(key, handle).chat?.conversation === conversationId) {
        return { key, handle };
      }
    }
  }
  return null;
}
