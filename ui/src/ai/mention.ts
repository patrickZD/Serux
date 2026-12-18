// The `@` menu of the chat box (T61, F-CTX-02). It quotes the last N lines of a
// connection, or the lines between two times. Line numbers come from the backend
// (`record_tail`, `record_range`), which counts lines the way `record_window`
// does; the text is read by `ai_send` from the record, never taken from here.
import { recordApi, recordSpanApi, type ExportSession, type RecordApi, type RecordSpanApi } from "../export/api";
import { cardOf, MAX_SELECTION_ROWS, normalizeRecord, type ReferenceCard } from "./references";

/**
 * A message above this many bytes (typed words plus quoted lines, after
 * redaction) needs a second yes before it is sent. `<CONTEXT_CONFIRM_BYTES>`
 * in tasks/v0.2.0/spec.md. The backend's own check (`LARGE_SEND_BYTES`, 64 KiB
 * of typed words) is separate and lets the same `confirmLarge` pass.
 */
export const CONTEXT_CONFIRM_BYTES = 32 * 1024;

/** The sizes offered for "last N lines". Never above the most one card can hold. */
export const RECENT_PRESETS: readonly number[] = [50, MAX_SELECTION_ROWS];

export type MentionApi = Pick<RecordApi, "list" | "window"> & RecordSpanApi;

export type MentionFailure = "too_long" | "empty" | "bad_time" | "failed" | "link_failed";
export type MentionResult = { ok: true; card: ReferenceCard } | { ok: false; reason: MentionFailure };

export interface MentionTrigger {
  /** Index of the `@` in the draft. */
  start: number;
  /** What was typed after the `@`, up to the cursor. */
  query: string;
}

/**
 * The `@` the cursor is in the word of, or `null`. An `@` right after a letter or
 * digit (an address such as `a@b`) is not a trigger; neither is one with a space
 * between it and the cursor.
 */
export function mentionAt(draft: string, cursor: number): MentionTrigger | null {
  const before = draft.slice(0, cursor);
  const found = /(^|[^\p{L}\p{N}])@([^\s@]*)$/u.exec(before);
  if (found === null) {
    return null;
  }
  const query = found[2] ?? "";
  return { start: before.length - query.length - 1, query };
}

/** The draft without the `@` word, and where the cursor goes. */
export function stripMention(draft: string, cursor: number, start: number): { draft: string; cursor: number } {
  return { draft: draft.slice(0, start) + draft.slice(cursor), cursor: start };
}

/** What a send carries at least: the typed words and every card, in UTF-8 bytes. */
export function estimateBytes(text: string, cards: readonly ReferenceCard[]): number {
  return new TextEncoder().encode(text).length + cards.reduce((sum, c) => sum + c.bytes, 0);
}

async function cardOfSpan(
  api: MentionApi,
  session: ExportSession,
  connection: string,
  span: { from: number; count: number },
): Promise<MentionResult> {
  if (span.count === 0) {
    return { ok: false, reason: "empty" };
  }
  if (span.count > MAX_SELECTION_ROWS) {
    return { ok: false, reason: "too_long" };
  }
  const window = await api.window(session.sessionName, connection, span.from, span.count);
  const first = window[0];
  if (first === undefined || first.line !== span.from) {
    return { ok: false, reason: "empty" };
  }
  return { ok: true, card: cardOf(session, connection, [normalizeRecord(first.text)], window, window.length) };
}

/** The card of the last `n` lines of a connection's record. */
export async function quoteRecent(
  api: MentionApi,
  session: ExportSession,
  connection: string,
  n: number,
): Promise<MentionResult> {
  if (!Number.isInteger(n) || n < 1) {
    return { ok: false, reason: "empty" };
  }
  if (n > MAX_SELECTION_ROWS) {
    return { ok: false, reason: "too_long" };
  }
  try {
    return await cardOfSpan(api, session, connection, await api.tail(session.sessionName, connection, n));
  } catch {
    return { ok: false, reason: "failed" };
  }
}

/** The card of the lines between two instants (epoch milliseconds, both included). */
export async function quoteRange(
  api: MentionApi,
  session: ExportSession,
  connection: string,
  fromMs: number,
  toMs: number,
): Promise<MentionResult> {
  if (!Number.isFinite(fromMs) || !Number.isFinite(toMs) || fromMs > toMs) {
    return { ok: false, reason: "bad_time" };
  }
  try {
    const span = await api.range(session.sessionName, connection, fromMs, toMs);
    return await cardOfSpan(api, session, connection, span);
  } catch {
    return { ok: false, reason: "failed" };
  }
}

/** The commands of the running app, looked up when used. Tests inject their own. */
export const liveMentionApi: MentionApi = {
  list: () => recordApi.list(),
  window: (session, connection, from, count) => recordApi.window(session, connection, from, count),
  tail: (session, connection, n) => recordSpanApi.tail(session, connection, n),
  range: (session, connection, fromMs, toMs) => recordSpanApi.range(session, connection, fromMs, toMs),
};
