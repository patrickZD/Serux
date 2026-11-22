// Storage commands (T42, DESIGN.md 4.13.2). Types mirror
// `src-tauri/src/storage_commands.rs`.
import { invoke } from "@tauri-apps/api/core";

export interface UsageView {
  sessions: number;
  bytes: number;
  /** How many sessions, and how much room, are past the retention now. */
  expiredSessions: number;
  expiredBytes: number;
  /** Conversation history, counted apart from the sessions (DESIGN.md 4.9.13). */
  conversations: number;
  conversationBytes: number;
  expiredConversations: number;
  expiredConversationBytes: number;
}

export interface CleanedView {
  removed: number;
  freedBytes: number;
  /** Session and conversation folder names that could not be removed. */
  failed: string[];
  /** Conversations removed, apart from `removed` (sessions). */
  removedConversations: number;
  freedConversationBytes: number;
}

export const storageUsage = (): Promise<UsageView> => invoke<UsageView>("storage_usage");

export const storageClean = (): Promise<CleanedView> => invoke<CleanedView>("storage_clean");
