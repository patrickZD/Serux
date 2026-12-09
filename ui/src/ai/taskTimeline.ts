// The task timeline: the index of one turn (DESIGN.md 3.6.4, AC-208). Pure. It reads only the
// items, so a resumed conversation gives the same rows as the live one. A row is a summary: the
// output of an action stays in its step row, and a reference shows where it came from, not what
// it holds.
import { actionDetail, actionState, argument, isAction, type ActionState } from "./actionStatus";
import type { Item, Reference } from "./api";
import { skillOf, type RiskByCall } from "./currentTask";
import { questionOutcome, type QuestionEnd } from "./question";

type ToolItem = Extract<Item, { kind: "tool_call" }>;

export type ReferenceSource = "record" | "text" | "file" | "image";
export type CardState = "waiting" | "done" | "failed";
export type QuestionState = QuestionEnd | "waiting" | "unknown";

export type TimelineRow =
  | { kind: "skill"; itemId: number; name: string }
  | {
      kind: "action";
      itemId: number;
      callId: string;
      command: string;
      risk: string | null;
      decision: string | null;
      state: ActionState;
      exitCode: number | null;
      durationMs: number | null;
      /** The `connection` argument of the call: the target the row names; `null` when absent. */
      connection: string | null;
      /**
       * A `run_command` on the exec channel (no `channel`, or `exec`). Its output is not in the
       * terminal, so the jump goes to the mirror bar instead (DESIGN.md 3.6.4).
       */
      viaExec: boolean;
    }
  | { kind: "person_run"; itemId: number; command: string; exitCode: number | null; durationMs: number }
  | { kind: "reference"; itemId: number; source: ReferenceSource }
  | { kind: "user_action"; itemId: number; state: CardState }
  | { kind: "question"; itemId: number; state: QuestionState };

export interface Timeline {
  /** The Skills loaded in the turn, in order, once each; the title carries them. */
  skills: string[];
  rows: TimelineRow[];
}

/** Whether the turn goes on, and which calls have an open approval card. */
export interface TimelineContext {
  live: boolean;
  awaiting: ReadonlySet<string>;
}

/** The last message of the person and everything after it. */
function lastTurn(items: readonly Item[]): readonly Item[] {
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (items[i]?.kind === "user") {
      return items.slice(i);
    }
  }
  return items;
}

function sourceOf(ref: Reference): ReferenceSource {
  return "kind" in ref ? ref.kind : "record";
}

function stringArg(item: ToolItem, key: string): string | null {
  const value = argument(item.input, key);
  return typeof value === "string" && value !== "" ? value : null;
}

/** Same rule as `mirrorRows.ts`: `run_command` runs on the exec channel unless it asks for `terminal`. */
function onExecChannel(item: ToolItem): boolean {
  const channel = argument(item.input, "channel");
  return item.name === "run_command" && (channel === undefined || channel === "exec");
}

function actionRow(item: ToolItem, ctx: TimelineContext, known: RiskByCall): TimelineRow {
  const detail = actionDetail(item);
  const state = actionState(item, { live: ctx.live, awaiting: ctx.awaiting.has(item.callId) });
  return {
    kind: "action",
    itemId: item.itemId,
    callId: item.callId,
    command: detail.command,
    risk: known[item.callId] ?? detail.risk,
    decision: detail.decision,
    state,
    exitCode: detail.exitCode,
    durationMs: detail.durationMs,
    connection: stringArg(item, "connection"),
    viaExec: onExecChannel(item),
  };
}

function inFlight(item: ToolItem): boolean {
  return item.state === "generating" || item.state === "running" || item.state === "asking";
}

function questionRow(item: ToolItem): TimelineRow {
  if (inFlight(item)) {
    return { kind: "question", itemId: item.itemId, state: "waiting" };
  }
  const outcome = questionOutcome(item.result);
  return { kind: "question", itemId: item.itemId, state: outcome?.state ?? "unknown" };
}

function userActionRow(item: ToolItem): TimelineRow {
  const state: CardState = inFlight(item) ? "waiting" : item.state === "failed" ? "failed" : "done";
  return { kind: "user_action", itemId: item.itemId, state };
}

function toolRow(item: ToolItem, ctx: TimelineContext, known: RiskByCall): TimelineRow | null {
  if (isAction(item.name)) {
    return actionRow(item, ctx, known);
  }
  if (item.name === "request_user_action") {
    return userActionRow(item);
  }
  return item.name === "ask_user" ? questionRow(item) : null;
}

/** The `user_run` notice: command, exit code (empty is none, never 0, RL-09), milliseconds. */
export function personRunRow(item: Extract<Item, { kind: "notice" }>): Extract<TimelineRow, { kind: "person_run" }> | null {
  const [command, code, ms] = item.text.split("	");
  const durationMs = Number(ms);
  if (command === undefined || command === "" || code === undefined || ms === undefined || !Number.isFinite(durationMs)) {
    return null;
  }
  const exitCode = code === "" || !Number.isInteger(Number(code)) ? null : Number(code);
  return { kind: "person_run", itemId: item.itemId, command, exitCode, durationMs };
}

export function timelineOf(items: readonly Item[], ctx: TimelineContext, known: RiskByCall): Timeline {
  const skills: string[] = [];
  const rows: TimelineRow[] = [];
  for (const item of lastTurn(items)) {
    if (item.kind === "user") {
      rows.push(...item.refs.map((ref): TimelineRow => ({ kind: "reference", itemId: item.itemId, source: sourceOf(ref) })));
      continue;
    }
    const skill = skillOf(item);
    if (skill !== null) {
      rows.push({ kind: "skill", itemId: item.itemId, name: skill });
      if (!skills.includes(skill)) {
        skills.push(skill);
      }
      continue;
    }
    let row: TimelineRow | null = null;
    if (item.kind === "tool_call") {
      row = toolRow(item, ctx, known);
    } else if (item.kind === "notice" && item.notice === "user_run") {
      row = personRunRow(item);
    }
    if (row !== null) {
      rows.push(row);
    }
  }
  return { skills, rows };
}
