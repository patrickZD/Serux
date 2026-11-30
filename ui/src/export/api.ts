// Export commands (T41, DESIGN.md 4.14.6). Types mirror
// `src-tauri/src/export_commands.rs`. The window sends a session folder name and a
// connection id, never a path: the place a file goes is chosen in a system dialog
// opened by the backend.
import { invoke } from "@tauri-apps/api/core";

export interface ExportConnection {
  id: string;
  kind: "serial" | "ssh";
  displayName: string;
  /** The name the save dialog starts with. */
  defaultFileName: string;
}

export interface ExportSession {
  sessionName: string;
  deviceId: string;
  deviceName: string;
  /** RFC 3339. */
  startedAt: string;
  /** Still being recorded, so an export is of what is there now. */
  inUse: boolean;
  connections: ExportConnection[];
}

export interface LogExported {
  fileName: string;
  lines: number;
  droppedPartialTail: boolean;
}

export interface DirExported {
  folderName: string;
  files: number;
  bytes: number;
}

export interface ExportApi {
  list: () => Promise<ExportSession[]>;
  /** `null` when the person closed the save dialog. */
  textLog: (session: string, connection: string, fileName: string) => Promise<LogExported | null>;
  /** `null` when the person closed the folder dialog. */
  sessionDir: (session: string) => Promise<DirExported | null>;
}

export const exportApi: ExportApi = {
  list: () => invoke<ExportSession[]>("export_list"),
  textLog: (session, connection, fileName) =>
    invoke<LogExported | null>("export_text_log", { session, connection, fileName }),
  sessionDir: (session) => invoke<DirExported | null>("export_session_dir", { session }),
};

export interface RecordLine {
  /** The line's number in the record, from 0. */
  line: number;
  /** RFC 3339 in Beijing time, to the millisecond. */
  time: string;
  dir: "rx" | "tx";
  /** Escaped text, as the text log writes it; a screen row's drawn text. */
  text: string;
  /** Screen rows only (DESIGN.md 4.14.7): the record lines the row covers, from `line` on. */
  span?: number;
}

export interface RecordHits {
  hits: RecordLine[];
  /** More lines matched than are listed. */
  truncated: boolean;
}

/** How the query is read (DESIGN.md 4.14.7). With `regex` on, the query is a regular expression. */
export interface RecordSearchOptions {
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
  /** Search the rows the terminal showed instead of record lines (DESIGN.md 4.14.7). */
  screen?: boolean;
}

/** How a window is read: record lines, or screen rows with `screen` on (DESIGN.md 4.14.7). */
export interface RecordWindowOptions {
  screen: boolean;
}

/** Stable codes of a refused pattern; the window shows its own sentence for each. */
export const PATTERN_ERROR_CODES = ["pattern_invalid", "pattern_too_long", "pattern_too_complex"] as const;
export type PatternErrorCode = (typeof PATTERN_ERROR_CODES)[number];

/** The code of a refused pattern in a rejection from `record_search`, if it is one. */
export function patternErrorCode(reason: unknown): PatternErrorCode | null {
  if (typeof reason === "object" && reason !== null && "code" in reason) {
    const code = (reason as { code: unknown }).code;
    return PATTERN_ERROR_CODES.find((known) => known === code) ?? null;
  }
  return null;
}

/** Reading a connection's record on disk (DESIGN.md 4.14.7). Read only. */
export interface RecordApi {
  list: () => Promise<ExportSession[]>;
  search: (session: string, connection: string, query: string, options: RecordSearchOptions) => Promise<RecordHits>;
  window: (
    session: string,
    connection: string,
    from: number,
    count: number,
    options?: RecordWindowOptions,
  ) => Promise<RecordLine[]>;
}

export const recordApi: RecordApi = {
  list: exportApi.list,
  search: (session, connection, query, options) =>
    invoke<RecordHits>("record_search", { session, connection, query, options }),
  window: (session, connection, from, count, options) =>
    invoke<RecordLine[]>("record_window", { session, connection, from, count, options }),
};

/** A run of consecutive record lines, numbered as `window` numbers them (T61). */
export interface RecordSpan {
  from: number;
  count: number;
}

/** Turning "the last N lines" and "between two times" into line numbers. Read only. */
export interface RecordSpanApi {
  /** The last `n` lines of the record, or all of it when shorter. */
  tail: (session: string, connection: string, n: number) => Promise<RecordSpan>;
  /** The lines received or sent from `fromMs` to `toMs` (epoch milliseconds, both included); `count` 0 when none. */
  range: (session: string, connection: string, fromMs: number, toMs: number) => Promise<RecordSpan>;
}

export const recordSpanApi: RecordSpanApi = {
  tail: (session, connection, n) => invoke<RecordSpan>("record_tail", { session, connection, n }),
  range: (session, connection, fromMs, toMs) =>
    invoke<RecordSpan>("record_range", { session, connection, fromMs, toMs }),
};
