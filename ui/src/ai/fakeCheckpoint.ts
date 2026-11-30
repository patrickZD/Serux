import type { CheckpointApi, CheckpointView, Impact, RollbackReply } from "./checkpointApi";

export function point(id: string, over: Partial<CheckpointView> = {}): CheckpointView {
  return {
    id,
    createdAt: "2026-11-27T10:00:00Z",
    turn: 1,
    reason: "user_message",
    messageCount: 0,
    toolCallCount: 0,
    deviceBytesSent: 0,
    skippedThrough: null,
    skipped: false,
    ...over,
  };
}

export interface FakeCheckpoints extends CheckpointApi {
  /** `[conversation, checkpoint]` of every rollback asked for. */
  rolledBack: Array<[string, string]>;
  /** The key every call was made with. */
  keys: Array<string | null>;
  setList: (list: CheckpointView[]) => void;
  setImpact: (impact: Impact) => void;
  /** Runs when a rollback is asked for, before it answers; throw to refuse. */
  onRollback: (run: () => Promise<void> | void) => void;
}

/** In-memory checkpoint commands for tests. */
export function createFakeCheckpoints(): FakeCheckpoints {
  let list: CheckpointView[] = [];
  let impact: Impact = { messages: 0, toolCalls: 0, deviceBytesSent: 0, pendingActions: 0 };
  let hook: () => Promise<void> | void = () => undefined;
  const fake: FakeCheckpoints = {
    rolledBack: [],
    keys: [],
    setList: (l) => {
      list = l;
    },
    setImpact: (i) => {
      impact = i;
    },
    onRollback: (run) => {
      hook = run;
    },
    list: async (key) => {
      fake.keys.push(key);
      return list;
    },
    impact: async (key) => {
      fake.keys.push(key);
      return impact;
    },
    rollback: async (key, conversation, checkpoint) => {
      fake.keys.push(key);
      fake.rolledBack.push([conversation, checkpoint]);
      await hook();
      // The window reads the rebuilt conversation from the event stream, not from the reply.
      return { impact, outcome: { snapshot: undefined, truncatedTurns: 0 } } as unknown as RollbackReply;
    },
  };
  return fake;
}
