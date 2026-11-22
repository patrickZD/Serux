import type { IDecoration, IMarker, Terminal } from "@xterm/xterm";

import type { BannerFrame } from "./banner";

/** The part of xterm the frame needs; a test can stand in for it. */
export type FrameHost = Pick<Terminal, "registerMarker" | "registerDecoration">;

const percent = (n: number): string => `${n}%`;

function line(className: string, inset: Record<string, string>): HTMLElement {
  const el = document.createElement("div");
  el.className = className;
  Object.assign(el.style, inset);
  return el;
}

/**
 * Fill the decoration element with the frame (DESIGN.md 3.1.10). The lines run
 * from the middle of the first row to the middle of the last one, and from the
 * middle of the first column to the middle of the last: where the box glyphs
 * would have been, but as CSS borders, so they have no gap between rows however
 * tall a row is. Safe to call again: xterm fires `onRender` on every refresh.
 */
export function paintFrame(el: HTMLElement, frame: BannerFrame): void {
  if (el.childElementCount > 0) {
    return;
  }
  const sideX = percent(50 / frame.width);
  const sideY = percent(50 / frame.height);
  el.classList.add("srx-banner-frame");
  el.append(line("srx-banner-frame__box", { left: sideX, right: sideX, top: sideY, bottom: sideY }));
  for (const row of frame.ruleRows) {
    el.append(
      line("srx-banner-frame__rule", {
        left: sideX,
        right: sideX,
        top: percent(((row + 0.5) / frame.height) * 100),
      }),
    );
  }
}

/**
 * Draw the frame over a banner that has just been written. The marker is put on
 * the first box row, counted back from the cursor, so the frame follows the
 * text when the screen scrolls. Returns what was drawn, or undefined when xterm
 * would not take a marker (alternate screen).
 */
export function drawBannerFrame(
  term: FrameHost,
  frame: BannerFrame,
): IDecoration | undefined {
  const marker: IMarker | undefined = term.registerMarker(-frame.rowsAboveCursor);
  if (marker === undefined) {
    return undefined;
  }
  const decoration = term.registerDecoration({
    marker,
    x: frame.left,
    width: frame.width,
    height: frame.height,
    layer: "top",
  });
  decoration?.onRender((el) => paintFrame(el, frame));
  return decoration;
}
