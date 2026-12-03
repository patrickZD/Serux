// What a step row says (DESIGN.md 3.6.1, mockup figure 15). Pure: the words come
// from the language files (RL-19), the numbers from the backend's summaries.
import type { TFunction } from "i18next";

import type { IconName } from "../theme/Icon";
import type { Item } from "./api";
import { actionLabel } from "./actionRow";
import { isAction } from "./actionStatus";
import { parseToolSummary, toolConnection } from "./toolSummary";
import { questionOutcome } from "./question";
import { userReplyOf } from "./userAction";
import { fetchHost, parseFetchSummary, parseSearchSummary, searchHits, searchQuery, webErrorKey } from "./webTool";

export type ToolItem = Extract<Item, { kind: "tool_call" }>;

/**
 * Which kind of step: terminal, web search, page read, or a request for the
 * person to act (mockup figure 15). Each has its icon and color.
 */
export type StepKind = "term" | "srch" | "page" | "user" | "act" | "skill" | "ask";

/** How the row stands. A call that never ended because the turn was stopped is `interrupted`. */
export type RowPhase = "running" | "asking" | "done" | "failed" | "interrupted";

/** The words on the right of the row, and how they are drawn. */
export interface StepMeta {
  text: string;
  tone: "plain" | "muted" | "fail";
}

export const STEP_ICON: Record<StepKind, IconName> = {
  term: "terminal",
  srch: "search",
  page: "stepPage",
  user: "userAction",
  act: "terminal",
  skill: "layers",
  ask: "askUser",
};

/** The default of `read_terminal`'s `last_n` (the tool schema). */
const DEFAULT_LINES = 200;

export function stepKind(name: string): StepKind {
  if (isAction(name)) {
    return "act";
  }
  if (name === "web_search") {
    return "srch";
  }
  if (name === "request_user_action") {
    return "user";
  }
  if (name === "load_skill") {
    return "skill";
  }
  if (name === "ask_user") {
    return "ask";
  }
  return name === "web_fetch" ? "page" : "term";
}

export function rowPhase(item: ToolItem, live: boolean): RowPhase {
  if (item.state === "generating" || item.state === "running" || item.state === "asking") {
    if (!live) {
      return "interrupted";
    }
    return item.state === "asking" ? "asking" : "running";
  }
  return item.state;
}

/** A connection's name: its tab's, or the id without its kind when the tab is gone. */
export function nameOf(id: string, lookup?: (id: string) => string | null): string {
  const named = lookup?.(id);
  if (named !== null && named !== undefined && named !== "") {
    return named;
  }
  const at = id.indexOf(":");
  return at < 0 ? id : id.slice(at + 1);
}

function argument(input: string, key: string): unknown {
  try {
    const parsed: unknown = JSON.parse(input);
    return typeof parsed === "object" && parsed !== null ? (parsed as Record<string, unknown>)[key] : undefined;
  } catch {
    // Still streaming in, or not JSON.
    return undefined;
  }
}

/** The tools the step rows have words for. Any other keeps its own name: it is not a terminal read. */
const TERMINAL_TOOLS = new Set(["read_terminal", "search_terminal", "list_connections"]);

function terminalLabel(t: TFunction, item: ToolItem, running: boolean, lookup?: (id: string) => string | null): string {
  if (!TERMINAL_TOOLS.has(item.name)) {
    return item.name;
  }
  if (item.name === "list_connections") {
    return t(running ? "ai.step.listRunning" : "ai.step.list");
  }
  const searching = item.name === "search_terminal";
  const connection = toolConnection(item.input);
  if (connection === null) {
    return t(searching ? "ai.step.searchBare" : "ai.step.readBare");
  }
  const name = nameOf(connection, lookup);
  if (running) {
    return t(searching ? "ai.step.searchRunning" : "ai.step.readRunning", { name });
  }
  if (searching) {
    const pattern = argument(item.input, "pattern");
    return typeof pattern === "string" && pattern !== "" ? t("ai.step.search", { name, pattern }) : t("ai.step.searchBare");
  }
  if (argument(item.input, "view") === "screen") {
    return t("ai.step.readScreen", { name });
  }
  const read = parseToolSummary(item.summary);
  const asked = argument(item.input, "last_n");
  const count = read?.count ?? (typeof asked === "number" ? asked : DEFAULT_LINES);
  return t("ai.step.readLines", { name, count });
}

function webLabel(t: TFunction, item: ToolItem, running: boolean): string {
  if (item.name === "web_search") {
    const query = searchQuery(item.input);
    if (query === null) {
      return t("ai.step.webSearchBare");
    }
    return running ? t("ai.step.webSearchRunning", { query }) : query;
  }
  const host = fetchHost(item.input);
  if (host === null) {
    return t("ai.step.webFetchBare");
  }
  return t(running ? "ai.step.webFetchRunning" : "ai.step.webFetch", { host });
}

/** The label: what the step reads or looks for, and "Reading …" style words while it runs. */
export function stepLabel(t: TFunction, item: ToolItem, phase: RowPhase, lookup?: (id: string) => string | null): string {
  const running = phase === "running";
  const kind = stepKind(item.name);
  if (kind === "user") {
    return userActionLabel(t, item);
  }
  if (kind === "ask") {
    return t("ai.ask.title");
  }
  if (kind === "act") {
    return actionLabel(t, item);
  }
  return kind === "term" ? terminalLabel(t, item, running, lookup) : webLabel(t, item, running);
}

/** "Action needed · what to do", or the bare words while the arguments still stream in. */
function userActionLabel(t: TFunction, item: ToolItem): string {
  const what = argument(item.input, "instruction");
  if (typeof what !== "string" || what.trim() === "") {
    return t("ai.userAction.title");
  }
  return t("ai.userAction.row", { what: what.trim() });
}

/** The code the backend puts first when a call needed a device and the tab had none. */
const NO_DEVICE_PREFIX = "错误：no_device。";

function failedMeta(t: TFunction, item: ToolItem): StepMeta {
  if (stepKind(item.name) !== "srch" && stepKind(item.name) !== "page") {
    const noDevice = [item.summary, item.result].some((text) => text?.startsWith(NO_DEVICE_PREFIX));
    return noDevice
      ? { text: t("ai.step.failedWhy", { why: t("ai.step.noDevice") }), tone: "fail" }
      : { text: t("ai.step.failed"), tone: "fail" };
  }
  const key = webErrorKey(item.summary, item.result);
  switch (key) {
    case "userDenied":
      return { text: t("ai.step.denied"), tone: "muted" };
    case "quota":
      return { text: t("ai.step.quota"), tone: "muted" };
    case "stopped":
      return { text: t("ai.step.interrupted"), tone: "muted" };
    case "other":
      return { text: t("ai.step.failed"), tone: "fail" };
    default:
      return { text: t("ai.step.failedWhy", { why: t(`ai.web.error.${key}`) }), tone: "fail" };
  }
}

function askText(t: TFunction, item: ToolItem): string | null {
  const end = questionOutcome(item.result);
  if (end === null) {
    return null;
  }
  return end.state === "answered" ? t("ai.ask.answered", { count: end.answered }) : t(`ai.ask.${end.state}`);
}

function doneText(t: TFunction, item: ToolItem, language: string): string | null {
  if (item.name === "request_user_action") {
    const reply = userReplyOf(item.result);
    return reply === null ? null : t(reply.done ? "ai.userAction.rowDone" : "ai.userAction.rowNotDone");
  }
  if (item.name === "web_search") {
    const found = parseSearchSummary(item.summary);
    if (found === null) {
      return null;
    }
    const count = found.count === 0 ? t("ai.step.noResults") : String(found.count);
    return found.service === null ? count : `${found.service} · ${count}`;
  }
  if (item.name === "web_fetch") {
    const read = parseFetchSummary(item.summary);
    if (read === null) {
      return null;
    }
    const size = new Intl.NumberFormat(language).format(read.count);
    const chars = t("ai.step.chars", { count: read.count, size });
    return read.cut ? `${chars} · ${t("ai.step.cut")}` : chars;
  }
  const read = parseToolSummary(item.summary);
  if (read === null) {
    return null;
  }
  if (read.unit === "hits" || read.unit === "connections") {
    return t(`ai.step.${read.unit}`, { count: read.count });
  }
  return read.cut ? t("ai.step.cut") : null;
}

/** The words on the right: the figures of a finished step, or why it did not finish. */
export function stepMeta(t: TFunction, item: ToolItem, phase: RowPhase, language: string): StepMeta | null {
  if (item.name === "ask_user" && (phase === "done" || phase === "failed")) {
    const text = askText(t, item);
    return text === null ? null : { text, tone: "plain" };
  }
  switch (phase) {
    case "running":
      return null;
    case "interrupted":
      return { text: t("ai.step.interrupted"), tone: "muted" };
    case "asking":
      return { text: t("ai.web.tool.asking"), tone: "plain" };
    case "failed":
      return failedMeta(t, item);
    case "done": {
      const text = doneText(t, item, language);
      return text === null ? null : { text, tone: "plain" };
    }
  }
}

/** A search opens to its results, anything else to what went back to the model. */
export function canOpen(item: ToolItem, phase: RowPhase): boolean {
  if (phase !== "done" && phase !== "failed") {
    return false;
  }
  // The reply is drawn under the row; there is nothing else to open.
  if (item.name === "request_user_action" || item.name === "ask_user") {
    return false;
  }
  if (item.name === "web_search" && phase === "done") {
    return searchHits(item.result ?? "").length > 0;
  }
  return (item.result ?? "") !== "";
}

/** Over the turn's limit: drawn grey, as a note and not as a failure. */
export function isMuted(item: ToolItem, phase: RowPhase): boolean {
  const web = stepKind(item.name) === "srch" || stepKind(item.name) === "page";
  return phase === "failed" && web && webErrorKey(item.summary, item.result) === "quota";
}
