// What the buttons of a code block may do with its text (DESIGN.md 3.6.6, ADR-0042).
// Pure functions: the window decides whether a button is usable, the backend still
// enforces who holds the connection.

export type PasteBlocked = "empty" | "multiline" | "control";

/** The command to put on the terminal's input line, or why this block cannot go there. */
export type PasteChoice = { command: string } | { blocked: PasteBlocked };

// 0x00 to 0x1F and 0x7F: a tab or an escape in the text would act on the device's line editor.
const CONTROL = /[\u0000-\u001f\u007f]/;

/**
 * One command line, without Enter. A single trailing newline is the end of the block's
 * line, not a second line. A leading `$ ` is the prompt the model drew, not part of the
 * command (the run button reads it the same way).
 */
export function pasteCommand(blockText: string): PasteChoice {
  const text = blockText.endsWith("\n") ? blockText.slice(0, -1) : blockText;
  if (text.includes("\n")) {
    return { blocked: "multiline" };
  }
  if (CONTROL.test(text)) {
    return { blocked: "control" };
  }
  const line = (text.startsWith("$ ") ? text.slice(2) : text).trim();
  return line === "" ? { blocked: "empty" } : { command: line };
}

const EXTENSIONS: Readonly<Record<string, string>> = {
  sh: "sh",
  bash: "sh",
  json: "json",
  yaml: "yaml",
  toml: "toml",
  py: "py",
  c: "c",
  h: "h",
};

/** The file name the save dialog starts with, from the language of the fence. */
export function fileNameFor(lang: string): string {
  const word = lang.trim().split(/\s+/)[0]?.toLowerCase() ?? "";
  return `code.${EXTENSIONS[word] ?? "txt"}`;
}
