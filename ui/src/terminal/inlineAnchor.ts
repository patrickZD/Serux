import type { IDisposable, IMarker, Terminal } from "@xterm/xterm";

// The one place that uses xterm's proposed decoration API for the inline chat
// (plan 5.5, spec Q16). A marker pins the box to the row under the selected one;
// the decoration draws over the rows below it without pushing them down, hides
// itself when the row scrolls off and keeps its content when it comes back. If a
// later xterm changes the API, this is the only file to look at.

/** The box is at most this many terminal rows tall; 6 rows is its natural height (experiment, was 10). */
export const MAX_INLINE_ROWS = 6;
const MIN_INLINE_ROWS = 3;

/** The part of xterm the anchor needs; a test can stand in for it. */
export type AnchorHost = Pick<Terminal, "registerMarker" | "registerDecoration" | "rows" | "cols"> & {
  buffer: { active: Pick<Terminal["buffer"]["active"], "baseY" | "cursorY" | "viewportY"> };
  /** Present on a real terminal: the push-down needs its DOM and render events. */
  element?: Terminal["element"];
  onRender?: Terminal["onRender"];
  onScroll?: Terminal["onScroll"];
  onResize?: Terminal["onResize"];
};

export interface InlineAnchor extends IDisposable {
  /** True when the box went away by itself: its row left the scrollback. */
  readonly lost: boolean;
}

/** Rows the box takes: the room under the selected row, within 3 and 10. */
export function inlineRows(totalRows: number, rowInViewport: number): number {
  const below = totalRows - rowInViewport - 1;
  return Math.min(MAX_INLINE_ROWS, Math.max(MIN_INLINE_ROWS, below));
}

/**
 * Pins a box under buffer line `line`. `onElement` gets the element the box is
 * drawn into, now and each time xterm draws it again. The element swallows mouse
 * and key events, so selecting or typing in the box never reaches the terminal.
 * Returns `null` when there is nowhere to pin it (the alternate screen).
 */
export function anchorBelow(
  term: AnchorHost,
  line: number,
  onElement: (el: HTMLElement) => void,
  onLost?: () => void,
): InlineAnchor | null {
  const { baseY, cursorY, viewportY } = term.buffer.active;
  const cursorLine = baseY + cursorY;
  // The row under the selection; on the last row of the buffer there is none, so the
  // box starts at the selected row itself.
  const marker = term.registerMarker(line + 1 - cursorLine) ?? term.registerMarker(line - cursorLine);
  if (marker === undefined) {
    return null;
  }
  const decoration = term.registerDecoration({
    marker,
    x: 0,
    width: term.cols,
    height: inlineRows(term.rows, line - viewportY),
    layer: "top",
  });
  if (decoration === undefined) {
    marker.dispose();
    return null;
  }
  const state = { lost: false };
  const rows = inlineRows(term.rows, line - viewportY);
  const push = pushRowsDown(term, marker, rows);
  const rendered = decoration.onRender((el) => {
    seal(el);
    onElement(el);
  });
  const gone = marker.onDispose(() => {
    state.lost = true;
    onLost?.();
  });
  return {
    get lost() {
      return state.lost;
    },
    dispose: () => {
      gone.dispose();
      push.dispose();
      rendered.dispose();
      decoration.dispose();
      marker.dispose();
    },
  };
}

const SEALED = ["mousedown", "mouseup", "click", "dblclick", "wheel", "keydown", "keyup", "keypress", "contextmenu"];

/** Marks the element once and cuts the events that would reach the terminal under it. */
function seal(el: HTMLElement): void {
  if (el.classList.contains("srx-inline-host")) {
    return;
  }
  el.classList.add("srx-inline-host");
  for (const type of SEALED) {
    el.addEventListener(type, (event) => event.stopPropagation());
  }
}

// ---- Push-down experiment (branch experiment/inline-push-down) ----
// xterm's DOM renderer lays each row out as a div in `.xterm-rows`. A spacer div the
// height of the box, put before the row under the selected one, moves the rows below
// down; the decoration (absolutely placed at that row's top) then sits in the gap.
// Depends on DOM renderer internals: the `.xterm-rows` class and one child per row.

const GAP_CLASS = "srx-inline-gap";

/** Keeps a spacer of `rows` rows before the viewport row that `marker` is on. */
function pushRowsDown(term: AnchorHost, marker: IMarker, rows: number): IDisposable {
  const spacer = document.createElement("div");
  spacer.className = GAP_CLASS;
  spacer.setAttribute("aria-hidden", "true");
  let gapTop = 0;
  const shift = () => shiftSelection(term.element, gapTop, spacer.isConnected ? spacer.getBoundingClientRect().height : 0);
  const place = () => {
    const rowsEl = term.element?.querySelector<HTMLElement>(".xterm-rows");
    if (rowsEl === null || rowsEl === undefined) {
      return;
    }
    const rowEls = Array.from(rowsEl.children).filter((c): c is HTMLElement => c !== spacer && c instanceof HTMLElement);
    const index = marker.line - term.buffer.active.viewportY;
    const target = rowEls[index];
    const first = rowEls[0];
    if (marker.isDisposed || target === undefined || first === undefined) {
      spacer.remove();
      return;
    }
    spacer.style.height = `${rows * first.getBoundingClientRect().height}px`;
    if (spacer.nextSibling !== target) {
      rowsEl.insertBefore(spacer, target);
    }
    gapTop = index * first.getBoundingClientRect().height;
    shift();
  };
  const subs = [term.onRender?.(place), term.onScroll?.(place), term.onResize?.(place)];
  // The renderer replaces the selection divs on its own schedule; fix them as they appear.
  const selection = term.element?.querySelector(".xterm-selection");
  const watcher = new MutationObserver(shift);
  if (selection !== null && selection !== undefined) {
    watcher.observe(selection, { childList: true });
  }
  place();
  const unmap = correctPointer(term.element, spacer);
  return {
    dispose: () => {
      unmap();
      watcher.disconnect();
      restoreSelection(term.element);
      for (const sub of subs) {
        sub?.dispose();
      }
      spacer.remove();
    },
  };
}

/**
 * The renderer draws the selection (and so the find highlight) as absolutely placed
 * divs at `row * rowHeight`, which ignores the gap. Divs under the gap move down by it;
 * one that crosses the gap is split in two. Each div is fixed once (`data-gap`).
 */
function shiftSelection(root: HTMLElement | undefined, gapTop: number, gap: number): void {
  const container = root?.querySelector<HTMLElement>(".xterm-selection");
  if (container === null || container === undefined || gap === 0) {
    return;
  }
  for (const div of Array.from(container.children)) {
    if (!(div instanceof HTMLElement) || div.dataset.gap !== undefined) {
      continue;
    }
    const top = parseFloat(div.style.top);
    const height = parseFloat(div.style.height);
    // Remember the renderer's own values, to give them back when the box closes.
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
}

/** Puts the selection divs back where the renderer drew them. */
function restoreSelection(root: HTMLElement | undefined): void {
  const container = root?.querySelector<HTMLElement>(".xterm-selection");
  for (const div of Array.from(container?.children ?? [])) {
    if (!(div instanceof HTMLElement) || div.dataset.gap === undefined) {
      continue;
    }
    if (div.dataset.gap === "clone") {
      div.remove();
    } else {
      const [top, height] = div.dataset.gap.split(",");
      div.style.top = `${top ?? ""}px`;
      div.style.height = height ?? "";
      delete div.dataset.gap;
    }
  }
}

const POINTER_TYPES = ["mousedown", "mouseup", "mousemove", "click", "dblclick", "contextmenu"];
const redispatched = new WeakSet<Event>();

/**
 * xterm maps a pointer to a row with one fixed row height, so every row under the gap
 * reads `gap` pixels too low. Pointer events over the terminal are caught before xterm,
 * their `clientY` is mapped back, and a copy is dispatched in their place.
 */
function correctPointer(root: HTMLElement | undefined, spacer: HTMLElement): () => void {
  if (root === undefined) {
    return () => {};
  }
  let dragging = false;
  const handler = (event: Event) => {
    if (!(event instanceof MouseEvent) || redispatched.has(event) || event.target === null) {
      return;
    }
    const target = event.target;
    const inScreen = target instanceof Element && root.contains(target) && target.closest(".srx-inline-host") === null;
    if (event.type === "mousedown" && inScreen) {
      dragging = true;
    }
    if (event.type === "mouseup") {
      // The drag ends after this event has been mapped.
      window.setTimeout(() => (dragging = false));
    }
    if (!inScreen && !dragging) {
      return;
    }
    const gap = spacer.getBoundingClientRect();
    if (gap.height === 0 || !spacer.isConnected || event.clientY <= gap.top) {
      return;
    }
    const mapped = event.clientY >= gap.bottom ? event.clientY - gap.height : gap.top;
    event.stopImmediatePropagation();
    const copy = new MouseEvent(event.type, {
      bubbles: true,
      cancelable: true,
      composed: true,
      view: event.view,
      detail: event.detail,
      screenX: event.screenX,
      screenY: event.screenY - (event.clientY - mapped),
      clientX: event.clientX,
      clientY: mapped,
      ctrlKey: event.ctrlKey,
      shiftKey: event.shiftKey,
      altKey: event.altKey,
      metaKey: event.metaKey,
      button: event.button,
      buttons: event.buttons,
      relatedTarget: event.relatedTarget,
    });
    redispatched.add(copy);
    event.target.dispatchEvent(copy);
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
