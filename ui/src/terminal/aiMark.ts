import type { IDisposable, Terminal } from "@xterm/xterm";

import i18next from "i18next";

/**
 * The private OSC number the backend writes before a command the AI ran
 * (`serux-console::fold::OSC_AI`). It is followed by `CHIP_CELLS` blanks.
 */
export const AI_MARK_OSC = 7701;

/** The cells under the chip: the width of "AI" and a gap (`fold::CHIP_CELLS`). */
export const AI_MARK_CELLS = 3;

/** The part of xterm the mark needs; a test can stand in for it. */
export type AiMarkHost = Pick<Terminal, "registerMarker" | "registerDecoration"> & {
  /** Where the cursor is: the fold writes the blanks under the chip there. */
  buffer: { active: Pick<Terminal["buffer"]["active"], "cursorX"> };
  /** Where escape sequences are seen. A stand-in without one never draws a chip. */
  parser?: Pick<Terminal["parser"], "registerOscHandler">;
};

/**
 * Draws an "AI" chip over the blanks the backend left in front of the command of a line
 * the AI ran (AC-181), after the prompt and never over it. The line itself is ordinary terminal text; only the chip is a
 * decoration, so scrollback, search and copy see the command as it was.
 *
 * Only the exact payload `ai` makes a chip. Whatever else a device puts in this
 * sequence is dropped, and the chip is made from text nodes of ours, so nothing the
 * device prints becomes markup (RL-15). The words come through `t()` (RL-19) and the
 * colors from `--srx-*` in terminal.css.
 */
export function registerAiMark(term: AiMarkHost): IDisposable {
  if (term.parser === undefined) {
    return { dispose: () => undefined };
  }
  return term.parser.registerOscHandler(AI_MARK_OSC, (data) => {
    if (data === "ai") {
      draw(term);
    }
    // Handled either way: an unknown payload is not shown as stray text.
    return true;
  });
}

function draw(term: AiMarkHost): void {
  try {
    const marker = term.registerMarker(0);
    if (marker === undefined) {
      // The alternate screen has no scrollback to put a marker in.
      return;
    }
    const decoration = term.registerDecoration({
      marker,
      // The blanks are written at the cursor, after the prompt the shell already printed.
      x: term.buffer.active.cursorX,
      width: AI_MARK_CELLS,
      height: 1,
    });
    decoration?.onRender((el) => paint(el));
  } catch {
    // Decorations are proposed API; without them the line shows blanks, nothing else.
  }
}

function paint(el: HTMLElement): void {
  if (el.childElementCount > 0 || el.textContent !== "") {
    return;
  }
  el.classList.add("srx-aimark");
  el.setAttribute("aria-label", i18next.t("terminal.aiMark.label"));
  el.textContent = i18next.t("terminal.aiMark.text");
}
