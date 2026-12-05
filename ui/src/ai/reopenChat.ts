/**
 * Opens a conversation that is not open in any chat, for the timeline's "go to conversation"
 * (T172, AC-214). It goes into a new chat of the tab, so the chat the person is reading keeps its
 * conversation. The backend resumes into the tab's current chat, and `openChat` makes the new
 * chat current. A refused resume closes the new chat again.
 */

import { asResumeFailure, type ResumeFailure } from "./api";
import type { ConversationStore } from "./conversationStore";

export type ReopenResult = { ok: true; handle: number } | { ok: false; failure: ResumeFailure };

/** The backend's resume, with the key of the tab and the conversation id. */
export type ResumeInto = (key: string, id: string) => Promise<unknown>;

export async function reopenChat(
  store: ConversationStore,
  resume: ResumeInto,
  key: string,
  id: string,
): Promise<ReopenResult> {
  let handle: number;
  try {
    handle = await store.openChat(key);
  } catch {
    // The tab is full or its connection is gone: nothing was opened.
    return { ok: false, failure: { kind: "unknown_connection" } };
  }
  try {
    await resume(key, id);
    return { ok: true, handle };
  } catch (reason) {
    await store.closeChat(key, handle).catch(() => undefined);
    return { ok: false, failure: asResumeFailure(reason) };
  }
}
