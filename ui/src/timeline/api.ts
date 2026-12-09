/**
 * The timeline panel's read commands (DESIGN.md 3.1.21, T172).
 * The window calls `open` when the panel is shown, `page` for data, and `close` when the
 * panel is closed or the session ends. The backend indexes files in a background thread
 * and pushes `timeline-appended` when new rows arrive.
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Where a row comes from (matches `serux_store::timeline::Source`). */
export type Source = "input" | "action" | "output" | "system";

export interface ActionRow {
  conversationId: string | null;
  /** The model id of the endpoint that proposed it; empty when not recorded. */
  model: string;
  risk: string;
  verdict: string;
  approver: string;
  ruleId: string | null;
  exitCode: number | null;
  status: string;
  durationMs: number | null;
}

export interface TimelineRow {
  ms: number;
  source: Source;
  connection: string;
  text: string;
  lines: number;
  detail: string;
  secret: boolean;
  action: ActionRow | null;
}

export interface TimelinePage {
  rows: TimelineRow[];
  matched: number;
  total: number;
  indexing: boolean;
  unreadable: number;
}

export interface Filter {
  connections?: string[];
  sources?: Source[];
  query?: string;
  /** Keeps only the AI actions of this conversation (DESIGN.md 3.1.21). */
  conversation?: string;
}

export interface Opened {
  total: number;
  connections: string[];
  indexing: boolean;
}

export interface TimelineError {
  kind: "not_found" | "unreadable" | "not_open";
}

export async function timelineOpen(sessionName: string): Promise<Opened> {
  return invoke<Opened>("timeline_open", { sessionName });
}

export async function timelinePage(
  sessionName: string,
  offset: number,
  limit: number,
  filter?: Filter,
): Promise<TimelinePage> {
  return invoke<TimelinePage>("timeline_page", {
    sessionName,
    request: { offset, limit, ...filter },
  });
}

export async function timelineClose(sessionName: string): Promise<void> {
  return invoke("timeline_close", { sessionName });
}

export interface AppendedPayload {
  sessionName: string;
  total: number;
}

/** Listen for new rows from the background indexer. */
export function onAppended(handler: (payload: AppendedPayload) => void): Promise<UnlistenFn> {
  return listen<AppendedPayload>("timeline-appended", (e) => handler(e.payload));
}
