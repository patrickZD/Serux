// The rows of the mirror strip (DESIGN.md 3.1.20, AC-212). Pure: the rows come from the chat
// items of the tab's conversation; only the live output is pushed from the backend.
import { actionDetail, actionState, type ActionState } from "../ai/actionStatus";
import type { Item } from "../ai/api";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/** What the strip needs to know besides the items. */
export interface MirrorContext {
  /** The connection id of the SSH tab. */
  connection: string;
  /** The turn goes on. */
  live: boolean;
  /** Calls with an open approval card. */
  awaiting: ReadonlySet<string>;
}

export interface MirrorRow {
  callId: string;
  itemId: number;
  /** What was sent, as text (RL-15). */
  command: string;
  state: ActionState;
  durationMs: number | null;
  exitCode: number | null;
}

export interface MirrorTurn {
  /** The item id of the person's message that began the turn; the first turn of a record has 0. */
  id: number;
  rows: MirrorRow[];
  /** Nothing in it can still change. Only the last turn of a live conversation is open. */
  done: boolean;
}

export interface MirrorSummary {
  total: number;
  counts: Partial<Record<ActionState, number>>;
}

function argument(input: string, key: string): unknown {
  try {
    const parsed: unknown = JSON.parse(input);
    return typeof parsed === "object" && parsed !== null ? (parsed as Record<string, unknown>)[key] : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Whether the call goes over the exec channel of the connection. On an SSH connection a call
 * runs there unless it asks for `terminal` (`Route` in `ai_exec.rs`); a command on the terminal
 * channel is in the terminal already and has no row.
 */
function onExecChannel(item: ToolItem): boolean {
  const channel = argument(item.input, "channel");
  return channel === undefined || channel === "exec";
}

function rowOf(item: ToolItem, ctx: MirrorContext): MirrorRow | null {
  if (item.name !== "run_command" || argument(item.input, "connection") !== ctx.connection || !onExecChannel(item)) {
    return null;
  }
  const detail = actionDetail(item);
  return {
    callId: item.callId,
    itemId: item.itemId,
    command: detail.command,
    state: actionState(item, { live: ctx.live, awaiting: ctx.awaiting.has(item.callId) }),
    durationMs: detail.durationMs,
    exitCode: detail.exitCode,
  };
}

/** The exec actions of the connection, grouped by the message of the person that began the turn. */
export function mirrorTurnsOf(items: readonly Item[], ctx: MirrorContext): MirrorTurn[] {
  const turns: MirrorTurn[] = [];
  let current: MirrorTurn = { id: 0, rows: [], done: true };
  const close = () => {
    if (current.rows.length > 0) {
      turns.push(current);
    }
  };
  for (const item of items) {
    if (item.kind === "user") {
      close();
      current = { id: item.itemId, rows: [], done: true };
    } else if (item.kind === "tool_call") {
      const row = rowOf(item, ctx);
      if (row !== null) {
        current.rows.push(row);
      }
    }
  }
  close();
  const last = turns[turns.length - 1];
  if (last !== undefined && ctx.live && last.id === lastTurnId(items)) {
    last.done = false;
  }
  return turns;
}

function lastTurnId(items: readonly Item[]): number {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    const item = items[i];
    if (item?.kind === "user") {
      return item.itemId;
    }
  }
  return 0;
}

/** The counts of the summary row of a turn: how many commands, and how each ended. */
export function summaryOf(rows: readonly MirrorRow[]): MirrorSummary {
  const counts: Partial<Record<ActionState, number>> = {};
  for (const row of rows) {
    counts[row.state] = (counts[row.state] ?? 0) + 1;
  }
  return { total: rows.length, counts };
}
