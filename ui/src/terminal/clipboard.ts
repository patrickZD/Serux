// Copy and paste in the terminal (DESIGN.md 3.1.10). xterm.js sends every key to
// the device, Ctrl+C and Ctrl+V included, so without this nothing can be copied
// out of the terminal or pasted into it with the keyboard.
//
// The keys follow Windows Terminal, which FAEs on Windows already know:
// - Ctrl+C copies when text is selected, and is the interrupt (sent) otherwise.
// - Ctrl+Shift+C and Ctrl+Insert always copy.
// - Ctrl+V, Ctrl+Shift+V and Shift+Insert paste.

/** What a key does in the terminal. */
export type ClipboardKey = "copy" | "paste" | "pass";

/** The modifier and key state that decides it. A plain object so tests need no DOM event. */
export interface KeyState {
  key: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
}

export function clipboardKey(e: KeyState, hasSelection: boolean): ClipboardKey {
  if (e.altKey || e.metaKey) {
    return "pass";
  }
  const key = e.key.toLowerCase();
  if (e.ctrlKey && key === "c") {
    return e.shiftKey || hasSelection ? "copy" : "pass";
  }
  if (e.ctrlKey && !e.shiftKey && key === "insert") {
    return "copy";
  }
  if (e.ctrlKey && key === "v") {
    return "paste";
  }
  if (e.shiftKey && !e.ctrlKey && key === "insert") {
    return "paste";
  }
  return "pass";
}

/**
 * Put `text` on the clipboard. Resolves to false when there was nothing to copy
 * or the system refused, so the caller can say so instead of failing silently.
 */
export async function copyText(
  text: string,
  clipboard: Pick<Clipboard, "writeText"> | undefined = globalThis.navigator?.clipboard,
): Promise<boolean> {
  if (text === "" || clipboard === undefined) {
    return false;
  }
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Read the clipboard for the Paste menu item. `null` when it cannot be read. */
export async function readText(
  clipboard: Pick<Clipboard, "readText"> | undefined = globalThis.navigator?.clipboard,
): Promise<string | null> {
  if (clipboard === undefined) {
    return null;
  }
  try {
    return await clipboard.readText();
  } catch {
    return null;
  }
}
