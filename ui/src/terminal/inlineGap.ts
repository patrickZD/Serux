import type { IDecoration, IDisposable, IMarker, Terminal } from "@xterm/xterm";

// The push-down of the inline chat: a gap of fixed height opens under the selected
// row and the rows below it move down (experiment branch experiment/inline-push-down).
// xterm has no API for space between rows. This file is the ONLY place that reaches
// into xterm's DOM renderer; `inlineGap.test.ts` fails when one of these is gone.

/**
 * Every xterm internal this file relies on. None of them is public API.
 *  - screen:      `.xterm-screen`. It gets `transform: translateY` to slide the rows up.
 *                 Its bounding rect is the origin xterm maps pointer pixels from.
 *  - rows:        `.xterm-rows`. One `div` child per terminal row, in order, never
 *                 reordered. A spacer `div` is put between two of them.
 *  - selection:   `.xterm-selection`. The renderer rebuilds its `div` children on each
 *                 selection change; each has an inline `top` and `height` in px
 *                 (`row * cellHeight`). Selection and find highlights are these divs.
 *  - decorations: `.xterm-decoration-container`. Each decoration element has an inline
 *                 `top` in px (`row * cellHeight`) that the renderer rewrites on render.
 * Behaviour relied on: pointer to row mapping is `floor((clientY - screenRect.top) /
 * cellHeight)` with one fixed cell height; the DOM renderer is in use (no canvas or
 * webgl addon).
 */
export const XTERM_DOM = {
  screen: ".xterm-screen",
  rows: ".xterm-rows",
  selection: ".xterm-selection",
  decorations: ".xterm-decoration-container",
} as const;

const GAP_CLASS = "srx-inline-gap";
const HOST_CLASS = "srx-inline-host";

/** The part of the terminal the gap needs; tests stand in for it. */
export type GapHost = Partial<Pick<Terminal, "element" | "onRender" | "onScroll" | "onResize" | "refresh">> & {
  readonly rows: number;
  readonly buffer: { active: Pick<Terminal["buffer"]["active"], "viewportY" | "baseY"> };
};

export interface GapHandle extends IDisposable {
  /** Pixels the row area was slid up to keep the newest rows in view. */
  readonly slidePx: number;
  /** Rows the gap takes now. */
  readonly rows: number;
  /**
   * The box wants `px` pixels. The gap grows to hold them, never past the most rows and never
   * more than the rows above can slide away; it does not shrink while the box is open.
   */
  wantPx: (px: number) => void;
}

/** How many rows the gap may take and where it starts. */
export interface GapSize {
  start: number;
  max: number;
}

const open = new WeakMap<object, { marker: IMarker; rows: number }>();

/**
 * How many rows the gap takes. It follows what the box wants, between the least and the most
 * rows. While the view shows the newest rows it also stays within what the rows above can slide
 * away (the spare pixels plus the rows above the selected one): past that the newest rows would
 * be pushed off the screen. Near the top of the screen the least rows win, and some rows below
 * stay hidden then.
 */
export function fitRows(a: {
  wanted: number;
  min: number;
  max: number;
  spare: number;
  rowH: number;
  index: number;
  live: boolean;
}): number {
  const wanted = Math.min(a.wanted, a.max);
  if (!a.live || a.rowH <= 0) {
    return Math.max(a.min, wanted);
  }
  const absorb = Math.floor((a.spare + Math.max(0, a.index - 1) * a.rowH) / a.rowH);
  return Math.max(a.min, Math.min(wanted, absorb));
}

/** The gap now open on `term`: the buffer line it sits before and its height in rows. */
export function activeGap(term: object): { line: number; rows: number } | null {
  const gap = open.get(term);
  return gap === undefined || gap.marker.isDisposed ? null : { line: gap.marker.line + 1, rows: gap.rows };
}

function px(value: string): number {
  const n = parseFloat(value);
  return Number.isNaN(n) ? 0 : n;
}

interface RowMap {
  rowsEl: HTMLElement;
  els: HTMLElement[];
  rowH: number;
}

function readRows(root: HTMLElement, spacer: HTMLElement): RowMap | null {
  const rowsEl = root.querySelector<HTMLElement>(XTERM_DOM.rows);
  const els = Array.from(rowsEl?.children ?? []).filter((c): c is HTMLElement => c instanceof HTMLElement && c !== spacer);
  const first = els[0];
  return rowsEl === null || first === undefined ? null : { rowsEl, els, rowH: first.getBoundingClientRect().height };
}

/**
 * How far the row area slides up so that the newest rows stay in view: the gap pushes
 * the bottom rows out by its height, less the spare pixels under the last row. It never
 * slides past the selected row (the row above the gap), which would hide it; then the
 * bottom rows that do not fit stay hidden.
 */
function slideFor(root: HTMLElement, m: RowMap, termRows: number, gapPx: number, index: number): number {
  const spare = Math.max(0, root.getBoundingClientRect().height - m.rowH * termRows);
  const missing = Math.max(0, gapPx - spare);
  return Math.min(missing, Math.max(0, (index - 1) * m.rowH));
}

/**
 * Whether to slide the rows up to keep the newest rows in view: only while the view
 * is at the newest rows. Scrolled up, the bottom rows are old ones and the top rows
 * must stay reachable.
 */
export function shouldSlide(active: { viewportY: number; baseY: number }): boolean {
  return active.viewportY >= active.baseY;
}

function setSlide(root: HTMLElement, slide: number): void {
  const screen = root.querySelector<HTMLElement>(XTERM_DOM.screen);
  if (screen !== null) {
    screen.style.transform = slide > 0 ? `translateY(${-slide}px)` : "";
  }
}

/**
 * Opens a gap of `rows` rows right after the viewport row that `marker` is on and keeps it
 * there while the terminal scrolls, renders and resizes. `own` is the inline box's
 * decoration; it already sits at the top of the gap and is left alone.
 */
export function openGap(
  term: GapHost,
  marker: IMarker,
  own: IDecoration,
  size: GapSize,
  onSlide?: (slidePx: number) => void,
  onRows?: (rows: number) => void,
): GapHandle {
  // Tells the owner (the time column) how far the rows are slid, each time it changes.
  let reported = -1;
  const report = (slide: number) => {
    if (slide !== reported) {
      reported = slide;
      onSlide?.(slide);
    }
  };
  const root = term.element;
  const spacer = document.createElement("div");
  spacer.className = GAP_CLASS;
  spacer.setAttribute("aria-hidden", "true");
  const state = {
    slide: undefined as number | undefined,
    gapTop: 0,
    live: true,
    rows: size.start,
    wanted: size.start,
    rowH: 0,
  };
  const overlays = root === undefined ? null : watchOverlays(root, spacer, state, own);
  // The rows the gap takes now; the box's element and the owner follow when it changes.
  const refit = (m: RowMap, index: number) => {
    const spare = root === undefined ? 0 : Math.max(0, root.getBoundingClientRect().height - m.rowH * term.rows);
    const next = fitRows({
      wanted: state.wanted,
      min: size.start,
      max: size.max,
      spare,
      rowH: m.rowH,
      index,
      live: shouldSlide(term.buffer.active),
    });
    if (next === state.rows) {
      return;
    }
    state.rows = next;
    state.slide = undefined;
    // The renderer reads the height from the options each time it draws the element.
    (own.options as { height?: number }).height = next;
    const record = open.get(term);
    if (record !== undefined) {
      record.rows = next;
    }
    onRows?.(next);
    term.refresh?.(0, term.rows - 1);
  };
  const place = () => {
    const m = root === undefined ? null : readRows(root, spacer);
    // Before the row under the marker's row; past the last row it is appended.
    const index = marker.line + 1 - term.buffer.active.viewportY;
    if (root === undefined || m === null || marker.isDisposed || index < 0 || index > m.els.length) {
      spacer.remove();
      if (root !== undefined) {
        setSlide(root, 0);
      }
      report(0);
      overlays?.refresh();
      return;
    }
    state.rowH = m.rowH;
    refit(m, index);
    spacer.style.height = `${state.rows * m.rowH}px`;
    const before = m.els[index] ?? null;
    if (spacer.parentElement !== m.rowsEl || spacer.nextSibling !== before) {
      m.rowsEl.insertBefore(spacer, before);
    }
    if (!shouldSlide(term.buffer.active)) {
      state.slide = 0;
      state.live = false;
    } else if (!state.live) {
      // Back at the newest rows: work the slide out again.
      state.slide = undefined;
      state.live = true;
    }
    state.slide ??= slideFor(root, m, term.rows, state.rows * m.rowH, index);
    state.gapTop = index * m.rowH;
    setSlide(root, state.slide);
    report(state.slide);
    overlays?.refresh();
  };
  // A resize changes the row area and where the rows wrap: work the slide out again on
  // the next render, when the row elements match the new size.
  const subs = [term.onRender?.(place), term.onScroll?.(place), term.onResize?.(() => (state.slide = undefined))];
  const unmap = root === undefined ? () => {} : correctPointer(root, spacer);
  open.set(term, { marker, rows: state.rows });
  place();
  return {
    get slidePx() {
      return state.slide ?? 0;
    },
    get rows() {
      return state.rows;
    },
    wantPx: (px) => {
      if (state.rowH > 0) {
        state.wanted = Math.max(state.wanted, Math.ceil(px / state.rowH));
        place();
      }
    },
    dispose: () => {
      open.delete(term);
      unmap();
      overlays?.dispose();
      subs.forEach((s) => s?.dispose());
      spacer.remove();
      if (root !== undefined) {
        setSlide(root, 0);
      }
    },
  };
}

interface Overlays extends IDisposable {
  refresh: () => void;
}

/**
 * The renderer places selection divs and decoration elements by `row * cellHeight`,
 * which ignores the gap. Those under the gap are moved down by it; a selection div that
 * crosses the gap is split in two. Both are rebuilt or rewritten by xterm on its own
 * schedule, so a MutationObserver puts the move back as soon as that happens.
 */
function watchOverlays(root: HTMLElement, spacer: HTMLElement, state: { gapTop: number }, own: IDecoration): Overlays {
  let applied = "";
  const refresh = () => {
    const gap = spacer.isConnected ? spacer.getBoundingClientRect().height : 0;
    const key = `${state.gapTop}|${gap}`;
    if (key !== applied) {
      // The gap moved or changed size: give every div back to the renderer first.
      shiftSelection(root, 0, 0);
      applied = key;
    }
    shiftSelection(root, state.gapTop, gap);
    shiftDecorations(root, state.gapTop, gap, own.element);
  };
  const watcher = new MutationObserver(refresh);
  const selection = root.querySelector(XTERM_DOM.selection);
  const layer = root.querySelector(XTERM_DOM.decorations);
  if (selection !== null) {
    watcher.observe(selection, { childList: true });
  }
  if (layer !== null) {
    watcher.observe(layer, { childList: true, subtree: true, attributes: true, attributeFilter: ["style"] });
  }
  return {
    refresh,
    dispose: () => {
      watcher.disconnect();
      shiftSelection(root, 0, 0);
      shiftDecorations(root, 0, 0, own.element);
    },
  };
}

/** Moves the selection divs under `gapTop` down by `gap`; `gap` 0 puts all back. */
function shiftSelection(root: HTMLElement, gapTop: number, gap: number): void {
  const container = root.querySelector<HTMLElement>(XTERM_DOM.selection);
  for (const div of Array.from(container?.children ?? [])) {
    if (!(div instanceof HTMLElement)) {
      continue;
    }
    const was = div.dataset.gap;
    if (gap === 0 && was !== undefined) {
      restoreSelectionDiv(div, was);
    } else if (gap > 0 && was === undefined) {
      moveSelectionDiv(div, container as HTMLElement, gapTop, gap);
    }
  }
}

function restoreSelectionDiv(div: HTMLElement, was: string): void {
  if (was === "clone") {
    div.remove();
    return;
  }
  const [top, height] = was.split(",");
  div.style.top = `${top ?? ""}px`;
  div.style.height = height ?? "";
  delete div.dataset.gap;
}

function moveSelectionDiv(div: HTMLElement, container: HTMLElement, gapTop: number, gap: number): void {
  const top = px(div.style.top);
  const height = px(div.style.height);
  // Remember the renderer's own values, to give them back when the gap closes.
  div.dataset.gap = `${top},${div.style.height}`;
  if (top >= gapTop) {
    div.style.top = `${top + gap}px`;
  } else if (top + height > gapTop) {
    const lower = div.cloneNode() as HTMLElement;
    lower.dataset.gap = "clone";
    div.style.height = `${gapTop - top}px`;
    lower.style.top = `${gapTop + gap}px`;
    lower.style.height = `${top + height - gapTop}px`;
    container.appendChild(lower);
  }
}

/** Decorations under the gap get a transform: the renderer rewrites `top`, not `transform`. */
function shiftDecorations(root: HTMLElement, gapTop: number, gap: number, own: HTMLElement | undefined): void {
  const layer = root.querySelector(XTERM_DOM.decorations);
  for (const el of Array.from(layer?.children ?? [])) {
    if (!(el instanceof HTMLElement) || el === own || el.classList.contains(HOST_CLASS)) {
      continue;
    }
    const want = gap > 0 && el.style.top !== "" && px(el.style.top) >= gapTop ? `translateY(${gap}px)` : "";
    if (el.style.transform !== want) {
      el.style.transform = want;
    }
  }
}

const POINTER_TYPES = ["mousedown", "mouseup", "mousemove", "click", "dblclick", "contextmenu"];
const redispatched = new WeakSet<Event>();

/** A copy of `event` as if the pointer were at `clientY`. */
function withClientY(event: MouseEvent, clientY: number): MouseEvent {
  return new MouseEvent(event.type, {
    bubbles: true,
    cancelable: true,
    composed: true,
    view: event.view,
    detail: event.detail,
    screenX: event.screenX,
    screenY: event.screenY - (event.clientY - clientY),
    clientX: event.clientX,
    clientY,
    ctrlKey: event.ctrlKey,
    shiftKey: event.shiftKey,
    altKey: event.altKey,
    metaKey: event.metaKey,
    button: event.button,
    buttons: event.buttons,
    relatedTarget: event.relatedTarget,
  });
}

/**
 * xterm maps a pointer to a row with one fixed row height, so every row under the gap
 * reads `gap` pixels too low. Pointer events over the terminal (and any drag that began
 * there) are caught before xterm, `clientY` is mapped back, and a copy is dispatched in
 * their place. In the gap itself the pointer reads as the first row under it.
 */
function correctPointer(root: HTMLElement, spacer: HTMLElement): () => void {
  let dragging = false;
  const handler = (event: Event) => {
    const target = event.target;
    if (!(event instanceof MouseEvent) || redispatched.has(event) || target === null) {
      return;
    }
    const inScreen = target instanceof Element && root.contains(target) && target.closest(`.${HOST_CLASS}`) === null;
    if (event.type === "mousedown" && inScreen) {
      dragging = true;
    }
    if (event.type === "mouseup") {
      // The drag ends after this event has been mapped.
      window.setTimeout(() => (dragging = false));
    }
    const gap = spacer.getBoundingClientRect();
    if ((!inScreen && !dragging) || gap.height === 0 || !spacer.isConnected || event.clientY <= gap.top) {
      return;
    }
    event.stopImmediatePropagation();
    const copy = withClientY(event, event.clientY >= gap.bottom ? event.clientY - gap.height : gap.top);
    redispatched.add(copy);
    target.dispatchEvent(copy);
  };
  for (const type of POINTER_TYPES) {
    window.addEventListener(type, handler, true);
  }
  return () => {
    for (const type of POINTER_TYPES) {
      window.removeEventListener(type, handler, true);
    }
  };
}
