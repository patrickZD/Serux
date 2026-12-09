// The state of an AI action as the step row shows it (DESIGN.md 3.5, T140). Pure.
//
// The window never decides a state from the model's words. It reads what the
// backend wrote into the tool result: the status line of `exec_result.rs`, the
// `状态：` line of `console_actions.rs`, or the `错误：<code>` of a command that
// was not sent. Whatever cannot be read is `unknown`, never `succeeded` (RL-09).
import type { Item } from "./api";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

/** The twelve states of DESIGN.md 3.5, in the order the table lists them. */
export const ACTION_STATES = [
  "proposed",
  "awaiting_approval",
  "denied",
  "rejected",
  "queued",
  "running",
  "succeeded",
  "failed",
  "completed",
  "timed_out",
  "cancelled",
  "unknown",
] as const;

export type ActionState = (typeof ACTION_STATES)[number];

/** How a state is drawn. Only `succeeded` is `ok` (green). */
export type StateTone = "muted" | "warn" | "info" | "ok" | "fail" | "caution";

const TONES: Record<ActionState, StateTone> = {
  proposed: "muted",
  awaiting_approval: "warn",
  denied: "muted",
  rejected: "muted",
  queued: "muted",
  running: "info",
  succeeded: "ok",
  failed: "fail",
  completed: "muted",
  timed_out: "caution",
  cancelled: "muted",
  unknown: "caution",
};

export function stateTone(state: ActionState): StateTone {
  return TONES[state];
}

/** The tools that send bytes to a device. `wait_for` and the readers do not. */
const ACTION_TOOLS = new Set(["run_command", "send_keys", "login"]);

export function isAction(name: string): boolean {
  return ACTION_TOOLS.has(name);
}

/** What else the row needs to know: whether the turn goes on, and whether a card of this call is open. */
export interface StateContext {
  live: boolean;
  awaiting: boolean;
}

/** Errors that mean the person said no. Every other error that sent nothing is `denied`. */
const REJECTED_CODES = new Set(["rejected_by_user", "user_cancelled"]);

function isState(word: string): word is ActionState {
  return (ACTION_STATES as readonly string[]).includes(word);
}

function errorCode(result: string): string | null {
  return /^错误：([a-z_]+)/.exec(result)?.[1] ?? null;
}

function statusWord(result: string): string | null {
  return /(?:^|\n)状态：([a-z_]+)/.exec(result)?.[1] ?? null;
}

function exitCodeOf(result: string): number | null | undefined {
  const m = /(?:^|\n)状态：[a-z_]+，退出码：(-?\d+|不可得)/.exec(result);
  if (m === null) {
    return undefined;
  }
  return m[1] === "不可得" ? null : Number(m[1]);
}

function finished(item: ToolItem): ActionState {
  const result = item.result ?? "";
  if (item.state === "failed") {
    const code = errorCode(result);
    if (code === "auth_failed") {
      return "failed";
    }
    // An error result is a call that did not run; one that ran has a status line.
    return code !== null && REJECTED_CODES.has(code) ? "rejected" : "denied";
  }
  const word = statusWord(result);
  if (word === null || !isState(word)) {
    return "unknown";
  }
  // RL-09: an end signal without an exit code is not a success.
  if (word === "succeeded" && exitCodeOf(result) === null) {
    return "unknown";
  }
  return word;
}

/** The state of an action call. Call it only for `isAction(item.name)`. */
export function actionState(item: ToolItem, ctx: StateContext): ActionState {
  if (item.state === "generating") {
    return ctx.live ? "proposed" : "cancelled";
  }
  if (item.state === "running" || item.state === "asking") {
    if (!ctx.live) {
      return "unknown";
    }
    return ctx.awaiting ? "awaiting_approval" : "running";
  }
  return finished(item);
}

/** What an open row shows, as text (RL-15). Empty or null when the result has no such part. */
export interface ActionDetail {
  command: string;
  /** The output between `[stdout]` and the end, as the backend sealed it. */
  output: string | null;
  exitCode: number | null;
  durationMs: number | null;
  /** `R0`, `R1`, `R2` or `U`, from the decision line. */
  risk: string | null;
  /** Who let it through, with the rule if one matched: the decision line after the level. */
  decision: string | null;
  /** Why the backend could not say how it ended (`write_failed`, `link_closed`, ...), if it said. */
  reason: string | null;
  /** The call is one that ends with an exit code. A key press never does, so it has no such row. */
  expectsExit: boolean;
}

/** One argument of a tool call's JSON input; `undefined` when absent or the input is not JSON. */
export function argument(input: string, key: string): unknown {
  try {
    const parsed: unknown = JSON.parse(input);
    return typeof parsed === "object" && parsed !== null ? (parsed as Record<string, unknown>)[key] : undefined;
  } catch {
    return undefined;
  }
}

/** What was sent, in the words the person approved. A login shows no credential reference. */
function commandOf(item: ToolItem): string {
  if (item.name === "run_command") {
    const command = argument(item.input, "command");
    return typeof command === "string" ? command : "";
  }
  if (item.name === "send_keys") {
    const keys = argument(item.input, "keys");
    if (Array.isArray(keys)) {
      return keys.filter((k): k is string => typeof k === "string").join(" ");
    }
    const text = argument(item.input, "text");
    return typeof text === "string" ? text : "";
  }
  return "";
}

export function actionDetail(item: ToolItem): ActionDetail {
  const result = item.result ?? "";
  const exit = exitCodeOf(result);
  const duration = /(?:^|\n)耗时：(\d+) ms/.exec(result)?.[1];
  const line = /(?:^|\n)判定：([^\n]*)/.exec(result)?.[1] ?? null;
  const split = line === null ? null : /^(R[0-3]|U)(?:，(.*))?$/.exec(line);
  const at = result.indexOf("[stdout]");
  const end = result.lastIndexOf("\n</device_output>");
  return {
    command: commandOf(item),
    output: at < 0 ? null : result.slice(at, end < 0 ? undefined : end),
    exitCode: exit ?? null,
    durationMs: duration === undefined ? null : Number(duration),
    risk: split?.[1] ?? null,
    decision: split === null ? line : (split[2] ?? null),
    reason: /(?:^|\n)原因：([a-z_:]+)/.exec(result)?.[1] ?? null,
    expectsExit: item.name === "run_command",
  };
}
