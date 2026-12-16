import type { IDecoration, Terminal } from "@xterm/xterm";

import { SHAPES } from "../theme/lucide";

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
  /** Where erase sequences are seen. A stand-in without them never retires the card. */
  parser?: Pick<Terminal["parser"], "registerCsiHandler">;
  buffer?: {
    readonly active: { readonly baseY: number; readonly cursorY: number; readonly cursorX?: number };
  };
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
    row.append(tickIcon(), node("span", "srx-banner-card__text", tick));
    card.append(row);
  }
  el.classList.add("srx-banner-host");
  el.append(card);
}

/**
 * The tick of a fact: the app's check icon (the permission-menu tick), drawn as SVG built
 * with DOM calls from the shape table, never markup text (RL-15). The terminal text
 * fallback of the banner keeps a character; the card does not.
 */
function tickIcon(): HTMLElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  for (const [k, v] of Object.entries({
    width: "13",
    height: "13",
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    "stroke-width": "2.5",
    "stroke-linecap": "round",
    "stroke-linejoin": "round",
    "aria-hidden": "true",
    "data-icon": "check",
  })) {
    svg.setAttribute(k, v);
  }
  for (const [tag, attrs] of SHAPES.check) {
    const part = document.createElementNS(ns, tag);
    for (const [k, v] of Object.entries(attrs)) {
      part.setAttribute(k, v);
    }
    svg.append(part);
  }
  const box = node("span", "srx-banner-card__check");
  box.append(svg);
  return box;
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
  let gone = false;
  const resize = term.onResize(() => {
    if (!gone) {
      decoration?.dispose();
      decoration = place();
    }
  });
  const erase = term.parser?.registerCsiHandler({ final: "J" }, (params) => {
    if (!gone && eraseReaches(term, marker.line, params[0])) {
      // The card is only a drawing over reserved rows. Once those rows were wiped
      // it would sit on whatever the device prints there next.
      gone = true;
      decoration?.dispose();
      marker.dispose();
      resize.dispose();
      erase?.dispose();
    }
    // Not handled here: xterm still does the erase.
    return false;
  });
  return true;
}

/**
 * Whether an erase in display (`CSI n J`) wipes any of the rows the card is drawn
 * over. xterm releases markers on rows it clears whole, so a full-screen erase
 * takes the card with it; an erase from the cursor to the end (`clear` on a
 * `TERM=linux` console) leaves the marker on the cursor's own row, which is the
 * card's first row when the cursor is at the top.
 */
function eraseReaches(term: BannerHost, top: number, mode: number | number[] | undefined): boolean {
  const active = term.buffer?.active;
  if (active === undefined || top < 0) {
    return false;
  }
  const cursor = active.baseY + active.cursorY;
  const bottom = top + CARD_ROWS - 1;
  switch (typeof mode === "number" ? mode : 0) {
    case 0:
      return cursor <= bottom;
    case 1:
      return cursor >= top;
    case 2:
      return bottom >= active.baseY;
    default:
      return false;
  }
}

/**
 * Whether nothing has been written to the screen yet. The card is drawn over blank rows
 * written for it and its ground is transparent, so it may only go where there is nothing
 * behind it: a board that prints as soon as the port opens fills those rows with its own
 * boot log and the two texts end up on top of each other.
 */
function empty(term: BannerHost): boolean {
  const active = term.buffer?.active;
  if (active === undefined) {
    return true;
  }
  return active.baseY === 0 && active.cursorY === 0 && (active.cursorX ?? 0) === 0;
}

/**
 * Put the banner on a terminal that is still empty. With a card, blank rows are
 * written and the card is drawn over them as a decoration on a marker at the
 * first of them, so it scrolls away with the buffer. If xterm cannot take the
 * decoration, if the text is not a card's, or if the screen already carries
 * output, the plain lines are written instead (`placeBanner`). Either way the
 * real log text is untouched: the card holds no buffer text, so a copy takes
 * only what the device sent.
 */
export function showBanner(term: BannerHost, text: string): void {
  // A local terminal has no banner and is handed an empty one: the plain-lines
  // form of nothing is still three blank lines, so the shell started low.
  if (text.trim() === "") {
    return;
  }
  const parts = parseBanner(text);
  if (parts !== null && empty(term) && registerCard(term, parts)) {
    term.write(new TextEncoder().encode(reserveRows()));
    return;
  }
  term.write(new TextEncoder().encode(placeBanner(text, term.cols)));
}
