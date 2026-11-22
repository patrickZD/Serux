export type ViewMode = "text" | "hex";
export type Charset = "utf8" | "gbk";

/** What the user picked. The charset is kept while in hex, for the way back. */
export interface ViewChoice {
  mode: ViewMode;
  charset: Charset;
}

/** The shape `terminal_set_view` reads (`ViewRequest` in src-tauri/src/terminal.rs). */
export type ViewRequest = { kind: "text"; charset: Charset } | { kind: "hex" };

export function viewRequest(choice: ViewChoice): ViewRequest {
  return choice.mode === "hex" ? { kind: "hex" } : { kind: "text", charset: choice.charset };
}
