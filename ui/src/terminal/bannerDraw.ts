import type { IDecoration, Terminal } from "@xterm/xterm";

import {
  CARD_ROWS,
  cardLayout,
  parseBanner,
  placeBanner,
  reserveRows,
  type BannerParts,
} from "./banner";

/** The part of xterm the card needs; a test can stand in for it. */
export type BannerHost = Pick<Terminal, "registerMarker" | "registerDecoration" | "write" | "cols" | "onResize"> & {
  options: { fontSize?: number };
};

const DEFAULT_FONT_SIZE = 14;

function node(tag: string, className: string, text?: string): HTMLElement {
  const el = document.createElement(tag);
  el.className = className;
  if (text !== undefined) {
    // textContent, never innerHTML: user and host names are text (RL-15).
    el.textContent = text;
  }
  return el;
}

function connectionLine(parts: BannerParts): HTMLElement {
  const line = node("div", "srx-banner-card__line");
  for (const segment of parts.connection) {
    line.append(node("span", segment.highlight ? "srx-banner-card__hl" : "srx-banner-card__text", segment.text));
  }
  return line;
}

/**
 * Fill the decoration element with the card (DESIGN.md 3.1.10): a rounded box
 * with the title, a divider, the connection line and the ticks. Colors and the
 * border live in terminal.css and come from `--srx-*` variables, so both
 * themes work. Safe to call again: xterm fires `onRender` on every refresh.
 */
export function paintCard(el: HTMLElement, parts: BannerParts, fontSize: number): void {
  if (el.childElementCount > 0) {
    return;
  }
  const card = node("div", "srx-banner-card");
  // Half a row of air above and below, so the card never touches the log.
  const air = `${50 / CARD_ROWS}%`;
  card.style.top = air;
  card.style.bottom = air;
  card.style.setProperty("--srx-banner-fs", `${fontSize}px`);
  const head = node("div", "srx-banner-card__head");
  head.append(node("span", "srx-banner-card__badge", ">_"), node("span", "srx-banner-card__title", parts.title));
  card.append(head, node("div", "srx-banner-card__rule"), connectionLine(parts));
  for (const tick of parts.ticks) {
    const row = node("div", "srx-banner-card__tick");
    row.append(node("span", "srx-banner-card__check", "✓"), node("span", "srx-banner-card__text", tick));
    card.append(row);
  }
  el.classList.add("srx-banner-host");
  el.append(card);
}

function registerCard(term: BannerHost, parts: BannerParts): boolean {
  const marker = term.registerMarker(0);
  if (marker === undefined) {
    return false;
  }
  const fontSize = term.options.fontSize ?? DEFAULT_FONT_SIZE;
  // The cell box depends on the width of the terminal now, so it is made again
  // whenever that changes: the AI panel opening or closing must not leave the card
  // off to one side. The reserved rows stay where they are.
  const place = (): IDecoration | undefined => {
    const layout = cardLayout(parts, term.cols);
    try {
      // Throws when the terminal was made without `allowProposedApi`.
      const made = term.registerDecoration({
        marker,
        x: layout.left,
        width: layout.width,
        height: layout.height,
        layer: "top",
      });
      made?.onRender((el) => paintCard(el, parts, fontSize));
      return made;
    } catch {
      return undefined;
    }
  };
  let decoration = place();
  if (decoration === undefined) {
    marker.dispose();
    return false;
  }
  term.onResize(() => {
    decoration?.dispose();
    decoration = place();
  });
  return true;
}

/**
 * Put the banner on a terminal that is still empty. With a card, blank rows are
 * written and the card is drawn over them as a decoration on a marker at the
 * first of them, so it scrolls away with the buffer. If xterm cannot take the
 * decoration, or the text is not a card's, the plain lines are written instead
 * (`placeBanner`). Either way the real log text is untouched: the card holds no
 * buffer text, so a copy takes only what the device sent.
 */
export function showBanner(term: BannerHost, text: string): void {
  const parts = parseBanner(text);
  if (parts !== null && registerCard(term, parts)) {
    term.write(new TextEncoder().encode(reserveRows()));
    return;
  }
  term.write(new TextEncoder().encode(placeBanner(text, term.cols)));
}
