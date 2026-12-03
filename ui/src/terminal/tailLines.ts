// The newest lines of one action's output, as plain text (DESIGN.md 3.1.20, AC-212).
// Kept in a ref by the strip, never in React state, and never rendered as HTML (RL-15).

/** Lines the strip shows per running action (`<MIRROR_TAIL_LINES>`). */
export const MIRROR_TAIL_LINES = 20;

/** The text held for the line being written; a longer line keeps its end. */
const MAX_LINE_CHARS = 64 * 1024;

/** A complete escape sequence: CSI, OSC (ends with BEL or ST), or a two-character escape. */
const ESCAPES = /\u001b\[[0-?]*[ -/]*[@-~]|\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)|\u001b[@-Z\\-_]/g;
/** Control characters that are not a line end, a tab or a carriage return. */
const CONTROLS = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g;

/**
 * The start of an escape sequence that has not ended yet at the end of `text`, or -1.
 * It is held back until the next chunk completes it.
 */
function openEscapeAt(text: string): number {
  const at = text.lastIndexOf("\u001b");
  if (at < 0) {
    return -1;
  }
  const rest = text.slice(at);
  const complete = new RegExp(`^(?:${ESCAPES.source})`);
  return complete.test(rest) ? -1 : at;
}

export class TailBuffer {
  private done: string[] = [];
  private current = "";
  private held = "";
  private cr = false;

  constructor(private readonly max: number = MIRROR_TAIL_LINES) {}

  push(chunk: string): void {
    let text = this.held + chunk;
    this.held = "";
    const open = openEscapeAt(text);
    if (open >= 0) {
      this.held = text.slice(open);
      text = text.slice(0, open);
    }
    text = text.replace(ESCAPES, "").replace(CONTROLS, "");
    for (const ch of text) {
      this.take(ch);
    }
    if (this.current.length > MAX_LINE_CHARS) {
      this.current = this.current.slice(-MAX_LINE_CHARS);
    }
  }

  private take(ch: string): void {
    if (ch === "\r") {
      // Decided by the next character: CRLF ends the line, a lone CR rewrites it.
      this.cr = true;
      return;
    }
    if (this.cr && ch !== "\n") {
      this.current = "";
    }
    this.cr = false;
    if (ch === "\n") {
      this.done.push(this.current);
      this.current = "";
      if (this.done.length > this.max) {
        this.done.splice(0, this.done.length - this.max);
      }
    } else {
      this.current += ch;
    }
  }

  /** The newest lines, oldest first, ending with the line still being written if it has text. */
  lines(): string[] {
    const all = this.current === "" ? [...this.done] : [...this.done, this.current];
    return all.slice(-this.max);
  }
}
