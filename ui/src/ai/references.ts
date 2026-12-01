// Reference cards (T60, F-CTX-01, F-CTX-03, DESIGN.md 4.9 `Send.refs`, 4.14.7).
//
// A card quotes lines of the session record, not of the xterm screen: screen
// rows are not record line numbers. The backend reads the content itself from
// (connection, fromLine, count) and trusts no text from the window, so the card
// only has to carry the right numbers. They are found by matching the selected
// text against the record; when that cannot be done exactly, there is no card
// and no line number is guessed.
//
// The matching runs on screen rows (DESIGN.md 4.14.7): the backend joins the
// record lines a typed command was cut into and draws them as the terminal
// did, and says how many record lines each row covers.
//
// A local terminal has no record (DESIGN.md 4.17.4). Its card carries the
// selected text itself, as `quote`; this is the one case where the text comes
// from the window, and the backend treats it like typed text.
import type { ExportSession, RecordApi, RecordLine } from "../export/api";
import type { Reference } from "./api";

/** The most lines `record_window` returns (DESIGN.md 4.14.7). A longer selection is refused. */
export const MAX_SELECTION_ROWS = 200;
/** Longest query `record_search` takes (DESIGN.md 4.14.7). */
const MAX_QUERY_CHARS = 200;
/** Hits whose window is read, nearest in time first. */
const MAX_CANDIDATES = 8;

export interface ReferenceCard {
  /** Window-local key; never sent. */
  id: string;
  /** The device whose record this quotes. Cards from `locateSelection` always have it. */
  deviceId?: string;
  deviceName: string;
  connection: string;
  /** Record line number of the first quoted line. */
  fromLine: number;
  /** Record lines quoted, typed lines between received ones included. */
  count: number;
  /** RFC 3339 receive time of the first and the last quoted line, read from the record. */
  fromTime: string;
  toTime: string;
  /** UTF-8 size of `lines` joined by line feeds, which is what the model is given. */
  bytes: number;
  /**
   * The text of the quoted lines: the screen rows for a located selection, the record's
   * escaped lines for an `@` card. Shown as text only (RL-15).
   */
  lines: string[];
  /** The first selected row, normalized, to find the place again in the terminal. */
  firstRow: string;
  /** Only for a local terminal's selection: the tab name and the text, sent as they are. */
  quote?: { label: string; text: string };
  /**
   * Only for an attached file: the token Rust gave it (DESIGN.md 4.17.5). The name is
   * `deviceName`, the size `bytes`, the number of lines `count`, the first lines `lines`.
   */
  file?: { id: string };
  /**
   * Only for an attached image (ADR-0063): the token Rust gave it and its type. The name is
   * `deviceName` and the size `bytes`; the card shows the name, a thumbnail and Remove only.
   */
  image?: { id: string; mediaType: string };
}

/** The most bytes a local terminal quote may have, as `MAX_QUOTE_BYTES` in the backend. */
export const MAX_QUOTE_BYTES = 64 * 1024;

export type QuoteFailure = "empty" | "too_long" | "too_big";

/** The lines of a quote: a CR LF is one break, and a last empty line is not a line. */
function quoteLines(text: string): string[] {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  while (lines.length > 0 && lines[lines.length - 1] === "") {
    lines.pop();
  }
  return lines;
}

/** Why a selection cannot be quoted, or `null` when it can: the backend's limits. */
export function checkQuote(text: string): QuoteFailure | null {
  if (text.trim() === "") {
    return "empty";
  }
  if (quoteLines(text).length > MAX_SELECTION_ROWS) {
    return "too_long";
  }
  return new TextEncoder().encode(text).length > MAX_QUOTE_BYTES ? "too_big" : null;
}

/** A card for a local terminal's selection. Check it with `checkQuote` first. */
export function quoteCard(connection: string, label: string, text: string): ReferenceCard {
  const lines = quoteLines(text);
  return {
    id: `${connection}#quote#${Date.now()}`,
    deviceName: label,
    connection,
    fromLine: 0,
    count: lines.length,
    fromTime: "",
    toTime: "",
    bytes: new TextEncoder().encode(text).length,
    lines,
    firstRow: normalizeRow(lines.find((l) => l.trim() !== "") ?? ""),
    quote: { label, text },
  };
}

/** One card per piece: a quote by its tab name and text, a record card by its lines. */
export function sameCard(a: ReferenceCard, b: ReferenceCard): boolean {
  if (a.image !== undefined || b.image !== undefined) {
    // The same picture attached twice gets two tokens: name and size decide.
    return a.image !== undefined && b.image !== undefined && a.deviceName === b.deviceName && a.bytes === b.bytes;
  }
  if (a.file !== undefined || b.file !== undefined) {
    // A file is the same when name and size are (the same file attached twice gets two tokens).
    return a.file !== undefined && b.file !== undefined && a.deviceName === b.deviceName && a.bytes === b.bytes;
  }
  if (a.quote !== undefined && b.quote !== undefined) {
    return a.quote.label === b.quote.label && a.quote.text === b.quote.text;
  }
  if (a.quote !== undefined || b.quote !== undefined) {
    return false;
  }
  return a.connection === b.connection && a.fromLine === b.fromLine && a.count === b.count;
}

export type LocateFailure =
  | "empty"
  | "too_long"
  | "no_session"
  | "no_hit"
  | "too_many"
  | "mismatch"
  | "ambiguous"
  | "failed";

export type LocateResult = { ok: true; card: ReferenceCard } | { ok: false; reason: LocateFailure };

/** The selected rows, without blank rows at either end. Blank rows inside are kept. */
export function selectionRows(text: string): string[] {
  const rows = text.split(/\r?\n/).map((r) => r.trim());
  let from = 0;
  let to = rows.length;
  while (from < to && rows[from] === "") {
    from += 1;
  }
  while (to > from && rows[to - 1] === "") {
    to -= 1;
  }
  return rows.slice(from, to);
}

/** What is looked up in the record: the first non-empty row, at most 200 characters. */
export function searchQuery(rows: readonly string[]): string {
  return (rows.find((r) => r !== "") ?? "").trim().slice(0, MAX_QUERY_CHARS).trim();
}

/** One colour or cursor sequence, as the record keeps it: the characters `\x1B[01;32m`. */
const ESCAPE = String.raw`\\x1B\[[0-9;?]*[ -/]*[@-~]`;
/** The most runs of the first row the search pattern spells out; the rest is checked by `matchRange`. */
const MAX_PATTERN_RUNS = 18;

/**
 * What is looked up in the record for a selection: a pattern for the first row
 * that lets colour sequences sit anywhere between its words. A shell prompt is
 * drawn in colour, so its record line has escapes inside `user@host:~$` and a
 * plain text search never finds it. The pattern only has to find the candidates;
 * `matchRange` then compares every row exactly.
 */
export function searchPattern(rows: readonly string[]): string {
  const first = (rows.find((r) => r !== "") ?? "").trim().slice(0, MAX_QUERY_CHARS);
  const runs = first.match(/\s+|[A-Za-z0-9_]+|[^\sA-Za-z0-9_]/g) ?? [];
  const between = `(?:${ESCAPE})*`;
  return runs
    .slice(0, MAX_PATTERN_RUNS)
    .map((run) => (/^\s/.test(run) ? String.raw`\s+` : run.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")))
    .join(between);
}

/**
 * A record line made comparable with a screen row: color and cursor sequences
 * and the window title a prompt sets, which the record keeps as `\x1B...` text,
 * are dropped and runs of white space (a tab is spread over spaces on screen)
 * become one space.
 */
export function normalizeRecord(text: string): string {
  return text
    .replace(/\\x1B\].*?(?:\\x07|\\x1B\\\\)/g, "")
    .replace(/\\x1B\[[0-9;?]*[ -/]*[@-~]/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function normalizeRow(row: string): string {
  return row.replace(/\s+/g, " ").trim();
}

/**
 * How a selected row may sit in its record line (AC-178). A drag can start or
 * end in the middle of a line, so the first row of several is the tail of its
 * line and the last is the head of its line; a lone row is a piece anywhere in
 * the line. Rows in between are whole lines.
 */
function rowFits(line: string, row: string, index: number, total: number): boolean {
  if (total === 1) {
    return row !== "" && line.includes(row);
  }
  if (index === 0) {
    return row !== "" && line.endsWith(row);
  }
  if (index === total - 1) {
    return row !== "" && line.startsWith(row);
  }
  return line === row;
}

/**
 * How many record lines, from the first, the rows cover; `null` when they do not
 * all match. The first line must be received text. Typed (tx) lines between
 * received ones are not on the screen, so they are skipped and counted in, and
 * so are the record lines a screen row covers (`span`).
 */
export function matchRange(rows: readonly string[], lines: readonly RecordLine[]): number | null {
  const first = lines[0];
  if (rows.length === 0 || first?.dir !== "rx") {
    return null;
  }
  let at = 0;
  let last = first;
  for (const [index, row] of rows.entries()) {
    while (lines[at]?.dir === "tx") {
      at += 1;
    }
    const candidate = lines[at];
    if (candidate === undefined || !rowFits(normalizeRecord(candidate.text), normalizeRow(row), index, rows.length)) {
      return null;
    }
    last = candidate;
    at += 1;
  }
  return last.line + (last.span ?? 1) - first.line;
}

function distance(hit: RecordLine, ms: number): number {
  const at = Date.parse(hit.time);
  return Number.isNaN(at) ? Number.POSITIVE_INFINITY : Math.abs(at - ms);
}

/** Received hits, nearest in time to `ms` first; in record order when there is no time. */
function ordered(hits: readonly RecordLine[], ms: number | null): RecordLine[] {
  const rx = hits.filter((h) => h.dir === "rx");
  return ms === null ? rx : [...rx].sort((a, b) => distance(a, ms) - distance(b, ms) || a.line - b.line);
}

export function cardOf(
  session: ExportSession,
  connection: string,
  rows: readonly string[],
  window: readonly RecordLine[],
  count: number,
): ReferenceCard {
  const start = window[0]?.line ?? 0;
  const used = window.filter((l) => l.line - start < count);
  const lines = used.map((l) => l.text);
  const first = used[0];
  const last = used[used.length - 1];
  return {
    id: `${connection}#${first?.line ?? 0}#${Date.now()}`,
    deviceId: session.deviceId,
    deviceName: session.deviceName,
    connection,
    fromLine: first?.line ?? 0,
    count,
    fromTime: first?.time ?? "",
    toTime: last?.time ?? "",
    bytes: new TextEncoder().encode(lines.join("\n")).length,
    lines,
    firstRow: rows.find((r) => r !== "") ?? "",
  };
}

/** The first window, among `candidates`, that all rows match: its start and length. */
async function verify(
  api: RecordApi,
  session: string,
  connection: string,
  rows: readonly string[],
  candidates: readonly RecordLine[],
): Promise<Array<{ window: RecordLine[]; count: number }>> {
  const found: Array<{ window: RecordLine[]; count: number }> = [];
  for (const hit of candidates.slice(0, MAX_CANDIDATES)) {
    const window = await api.window(session, connection, hit.line, MAX_SELECTION_ROWS, { screen: true });
    const count = matchRange(rows, window);
    if (count !== null && window[0]?.line === hit.line) {
      found.push({ window, count });
    }
  }
  return found;
}

/**
 * Finds the record lines the selected text is, and makes the card. `selectionMs`
 * is the receive time of the selection's first screen row, when the time column
 * has one; it chooses between repeated texts. Every failure is a value, never a
 * guess.
 */
export async function locateSelection(
  api: RecordApi,
  connection: string,
  selectionText: string,
  selectionMs: number | null,
): Promise<LocateResult> {
  const rows = selectionRows(selectionText);
  if (rows.length === 0) {
    return { ok: false, reason: "empty" };
  }
  if (rows.length > MAX_SELECTION_ROWS) {
    return { ok: false, reason: "too_long" };
  }
  try {
    const sessions = await api.list();
    const session = sessions.find((s) => s.inUse && s.connections.some((c) => c.id === connection));
    if (session === undefined) {
      return { ok: false, reason: "no_session" };
    }
    const options = { caseSensitive: false, wholeWord: false, regex: true, screen: true };
    const found = await api.search(session.sessionName, connection, searchPattern(rows), options);
    const candidates = ordered(found.hits, selectionMs);
    if (candidates.length === 0) {
      return { ok: false, reason: "no_hit" };
    }
    // Some matching lines are not listed, so the nearest one may be among them.
    if (found.truncated) {
      return { ok: false, reason: "too_many" };
    }
    const good = await verify(api, session.sessionName, connection, rows, candidates);
    if (good.length === 0) {
      return { ok: false, reason: "mismatch" };
    }
    if (selectionMs === null && good.length > 1) {
      return { ok: false, reason: "ambiguous" };
    }
    const best = good[0];
    return best === undefined
      ? { ok: false, reason: "mismatch" }
      : { ok: true, card: cardOf(session, connection, rows, best.window, best.count) };
  } catch {
    return { ok: false, reason: "failed" };
  }
}

/**
 * What `ai_send` takes: ids and numbers only. The backend reads the text from the record.
 * The device is the card's own, which may differ from the tab the message is sent from.
 */
export function toRefs(cards: readonly ReferenceCard[]): Reference[] {
  return cards.map((c) =>
    c.image !== undefined
      ? { kind: "image" as const, id: c.image.id }
      : c.file !== undefined
        ? { kind: "file" as const, id: c.file.id }
      : c.quote !== undefined
        ? { kind: "text" as const, label: c.quote.label, text: c.quote.text }
        : {
          ...(c.deviceId === undefined ? {} : { device: c.deviceId }),
          connection: c.connection,
          fromLine: c.fromLine,
          count: c.count,
        },
  );
}
