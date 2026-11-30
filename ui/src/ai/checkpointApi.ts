// Checkpoint commands (T146, T147; DESIGN.md 4.13.3). Types mirror
// `src-tauri/src/checkpoint_commands.rs`. The window sends ids, never paths.
import { invoke } from "@tauri-apps/api/core";

import type { ResumeOutcome } from "./api";

export type CheckpointReason = "user_message" | "pending_action";

export interface CheckpointView {
  id: string;
  createdAt: string;
  turn: number;
  reason: CheckpointReason;
  messageCount: number;
  toolCallCount: number;
  deviceBytesSent: number;
  skippedThrough: number | null;
  /** Inside the range of an earlier rollback: it cannot be a rollback point. */
  skipped: boolean;
}

/** What a rollback to one checkpoint folds away (AC-182). */
export interface Impact {
  messages: number;
  toolCalls: number;
  deviceBytesSent: number;
  pendingActions: number;
}

export interface RollbackReply {
  impact: Impact;
  outcome: ResumeOutcome;
}

/** The `{ kind }` object the backend rejects with; `failed` for anything else. */
export interface CheckpointFailure {
  kind: string;
}

export function asCheckpointFailure(reason: unknown): CheckpointFailure {
  if (
    typeof reason === "object" &&
    reason !== null &&
    typeof (reason as { kind?: unknown }).kind === "string"
  ) {
    return reason as CheckpointFailure;
  }
  return { kind: "failed" };
}

/** What the rollback UI calls. Injected, so tests need no Tauri. */
/** `key` is the tab the conversation is open in (ADR-0062), `null` for the general conversation. */
export interface CheckpointApi {
  list: (key: string | null, conversationId: string) => Promise<CheckpointView[]>;
  impact: (key: string | null, conversationId: string, checkpointId: string) => Promise<Impact>;
  rollback: (key: string | null, conversationId: string, checkpointId: string) => Promise<RollbackReply>;
}

async function call<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (reason) {
    throw asCheckpointFailure(reason);
  }
}

export const liveCheckpointApi: CheckpointApi = {
  list: (key, conversationId) => call("checkpoint_list", { key, conversationId }),
  impact: (key, conversationId, checkpointId) =>
    call("checkpoint_impact", { key, conversationId, checkpointId }),
  rollback: (key, conversationId, checkpointId) =>
    call("checkpoint_rollback", { key, conversationId, checkpointId }),
};
