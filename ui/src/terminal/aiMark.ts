import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";

/**
 * The private OSC number the backend writes around a command the AI ran
 * (`serux-console::fold::OSC_AI`): `ai-begin` before the command, `ai-end` after its tag.
 */
export const AI_MARK_OSC = 7701;

/** The part of xterm the wash needs; a test can stand in for it. */
export type AiMarkHost = Pick<Terminal, "cols" | "registerMarker" | "registerDecoration"> & {
  /** Where escape sequences are seen. A stand-in without one never draws a wash. */
  parser?: Pick<Terminal["parser"], "registerOscHandler">;
};

export interface AiMarkOptions {
  /**
   * The color of the tick on the scrollbar track where the command is (maintainer 2026-12-13).
   * Read when the wash is drawn, so a theme change applies to the next command. The ruler is a
   * canvas and needs a plain color, so the caller resolves the `--srx-*` variable. Empty: no tick.
   */
  rulerColor?: () => string;
}

/**
 * Washes the rows of a command the AI ran with a faint color (AC-181), rows a long command
 * wrapped onto included. The words are in the line itself: the backend writes the command, two
 * spaces and the plain text `[AI]` in green, so scrollback, search and copy see the same text
 * as the screen. Only the wash is a decoration.
 *
 * It goes from the row of the `ai-begin` mark to the row of the `ai-end` mark. Any other text in
 * the sequence is dropped, and the wash has no text of its own, so nothing the device prints becomes
 * markup (RL-15). The color is `--srx-*` in terminal.css (RL-19).
 */
export function registerAiMark(term: AiMarkHost, options: AiMarkOptions = {}): IDisposable {
  if (term.parser === undefined) {
    return { dispose: () => undefined };
  }
  let begin: IMarker | undefined;
  return term.parser.registerOscHandler(AI_MARK_OSC, (data) => {
    if (data === "ai-begin") {
      // Marks the row the cursor is on; the command is written there.
      begin = safeMarker(term);
    } else if (data === "ai-end" && begin !== undefined) {
      wash(term, begin, safeMarker(term), options.rulerColor?.() ?? "");
      begin = undefined;
    }
    // Handled either way: an unknown payload is not shown as stray text.
    return true;
  });
}

function safeMarker(term: AiMarkHost): IMarker | undefined {
  try {
    // The alternate screen has no scrollback to put a marker in: `undefined` then.
    return term.registerMarker(0);
  } catch {
    return undefined;
  }
}

function wash(term: AiMarkHost, begin: IMarker, end: IMarker | undefined, rulerColor: string): void {
  if (end === undefined) {
    return;
  }
  try {
    const decoration = term.registerDecoration({
      marker: begin,
      x: 0,
      width: term.cols,
      height: Math.max(1, end.line - begin.line + 1),
      ...(rulerColor === "" ? {} : { overviewRulerOptions: { color: rulerColor, position: "full" as const } }),
    });
    decoration?.onRender((el) => el.classList.add("srx-aiwash"));
  } catch {
    // Decorations are proposed API; without them the line shows its tag, nothing else.
  }
}
