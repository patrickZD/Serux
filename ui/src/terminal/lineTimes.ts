// Host receive time of each terminal line (F-SER-05, T27). The backend sends the
// time of the first chunk of every batch. A marker is put on the line the cursor
// is on when that batch starts to be written; xterm moves the marker as the
// terminal scrolls and disposes it when its line leaves the scrollback, so no
// line numbers are kept by hand.

/** `HH:MM:SS.mmm` of an epoch time in a zone given as minutes east of UTC. */
export function formatClock(epochMs: number | null, zoneOffsetMinutes: number): string {
  if (epochMs === null) {
    return "";
  }
  const local = new Date(epochMs + zoneOffsetMinutes * 60_000);
  const two = (n: number) => String(n).padStart(2, "0");
  const ms = String(local.getUTCMilliseconds()).padStart(3, "0");
  return `${two(local.getUTCHours())}:${two(local.getUTCMinutes())}:${two(local.getUTCSeconds())}.${ms}`;
}

const two = (n: number) => String(n).padStart(2, "0");

/** `MM-DD` of an epoch time in a zone given as minutes east of UTC. */
export function formatDate(epochMs: number | null, zoneOffsetMinutes: number): string {
  if (epochMs === null) {
    return "";
  }
  const local = new Date(epochMs + zoneOffsetMinutes * 60_000);
  return `${two(local.getUTCMonth() + 1)}-${two(local.getUTCDate())}`;
}

/** `YYYY-MM-DD HH:MM:SS.mmm`, for the hover text of a time. */
export function formatFull(epochMs: number | null, zoneOffsetMinutes: number): string {
  if (epochMs === null) {
    return "";
  }
  const local = new Date(epochMs + zoneOffsetMinutes * 60_000);
  return `${local.getUTCFullYear()}-${formatDate(epochMs, zoneOffsetMinutes)} ${formatClock(epochMs, zoneOffsetMinutes)}`;
}

/** A number that is the same for every time on one local calendar day, and differs between days. */
export function dayOf(epochMs: number, zoneOffsetMinutes: number): number {
  return Math.floor((epochMs + zoneOffsetMinutes * 60_000) / 86_400_000);
}

export interface Stamp {
  line: number;
  ms: number;
}

/** The time that goes with `line`: the last stamp at or above it, or null above the first. */
export function timeForLine(stamps: readonly Stamp[], line: number): number | null {
  let found: number | null = null;
  for (const stamp of stamps) {
    if (stamp.line > line) {
      break;
    }
    found = stamp.ms;
  }
  return found;
}

/**
 * Whether a batch that starts with the cursor on `cursorLine` gets a stamp. The
 * newest stamp is `last`. A line that began in an earlier batch keeps its first
 * time, and a stamp is never put above an older one, which would break the order
 * (a progress bar that moves up and rewrites a row is not a new line).
 */
export function needsStamp(last: Stamp | undefined, cursorLine: number): boolean {
  return last === undefined || cursorLine > last.line;
}

/** What the recorder uses of a terminal, so it is tested without xterm. */
export interface StampMarker {
  readonly line: number;
  dispose(): void;
}

export interface StampTerminal {
  readonly buffer: {
    readonly active: {
      readonly baseY: number;
      readonly cursorY: number;
      /** Column of the cursor. 0 means nothing was written on its row yet. */
      readonly cursorX: number;
      readonly type: "normal" | "alternate";
      /**
       * A row of the buffer. `isWrapped` is true for the continuation of a line
       * that did not fit the width: it is the same line, so it has no time of its
       * own. Absent in a terminal that does not say, which then counts as not wrapped.
       */
      getLine?(y: number):
        | {
            readonly isWrapped?: boolean;
            /** The text of the row. With `trimRight`, the trailing blanks are cut. */
            translateToString?(trimRight?: boolean): string;
          }
        | undefined;
    };
  };
  /** Where the recorder hears about the screen being erased. Absent in a stand-in. */
  readonly parser?: {
    registerCsiHandler(
      id: { final: string },
      callback: (params: ReadonlyArray<number | number[]>) => boolean,
    ): { dispose(): void };
  };
  /** `offset` is relative to the cursor row: 0 is the cursor's own line. */
  registerMarker(offset?: number): StampMarker | undefined;
}

export class FrameStamps {
  private readonly markers: Array<{ marker: StampMarker; ms: number }> = [];
  /**
   * A marker on the line the batch being written started on. A line number would
   * be wrong once the terminal trims its oldest lines while the batch is
   * written; a marker moves with them, and reads -1 when its line was trimmed.
   */
  private start: StampMarker | undefined;
  /** True when `start` is also one of the stamps, so `settle` must keep it. */
  private startIsStamp = false;
  /** Terminals whose erase sequences are already listened to. */
  private readonly watched = new WeakSet<object>();
  /**
   * The terminal the markers are in. The panel makes a new terminal when its terminal effect runs
   * again and replays the record into it; markers of the old one keep their line numbers after it
   * is disposed, so they are dropped when another terminal is written to.
   */
  private owner: object | undefined;
  /** The screen was erased while the batch being written was parsed. */
  private erasedInBatch = false;

  /**
   * Listens for "erase the whole screen" (`CSI 2 J`, which `clear` sends) on `term`.
   * The rows wiped keep their markers, so without this their old times would stay
   * on empty rows. Safe to call on every write: a terminal is hooked once.
   */
  watch(term: StampTerminal): void {
    if (this.watched.has(term) || term.parser === undefined) {
      return;
    }
    this.watched.add(term);
    term.parser.registerCsiHandler({ final: "J" }, (params) => {
      // ED 2 wipes the screen. ED 0 and 1 wipe part of it, and ED 3 only the
      // scrollback, which xterm already releases the markers of.
      if (params[0] === 2) {
        this.eraseScreen(term);
      }
      // Not handled here: xterm still does the erase.
      return false;
    });
  }

  /**
   * Drops the stamps of the rows on the screen. A stamp above the screen belongs to
   * a line in the scrollback, which the erase does not touch, so it stays.
   */
  private eraseScreen(term: StampTerminal): void {
    const top = term.buffer.active.baseY;
    this.dropStart();
    const kept: Array<{ marker: StampMarker; ms: number }> = [];
    for (const entry of this.markers) {
      if (entry.marker.line >= top) {
        entry.marker.dispose();
      } else {
        kept.push(entry);
      }
    }
    this.markers.length = 0;
    this.markers.push(...kept);
    this.erasedInBatch = true;
  }

  /** Call before writing a batch. `ms` is the host time of its first chunk. */
  record(term: StampTerminal, ms: number): void {
    if (this.owner !== term) {
      this.clear();
      this.owner = term;
    }
    const active = term.buffer.active;
    // The alternate screen (vim, htop, menuconfig) redraws rows over and over, so
    // a time on a row means nothing there.
    this.dropStart();
    if (active.type === "alternate") {
      return;
    }
    this.prune();
    const marker = term.registerMarker(0);
    this.start = marker;
    const here = active.baseY + active.cursorY;
    // A batch that picks up in the middle of a wrapped line continues that line.
    const continuation = active.getLine?.(here)?.isWrapped === true;
    if (marker !== undefined && !continuation && needsStamp(this.newest(), here)) {
      this.markers.push({ marker, ms });
      this.startIsStamp = true;
    }
  }

  /**
   * Call after a batch was written. Gives every line the batch began a stamp of
   * its own, so each line of a burst has a time and not only the first one.
   */
  settle(term: StampTerminal, ms: number): void {
    const start = this.start;
    const active = term.buffer.active;
    if (this.erasedInBatch) {
      this.erasedInBatch = false;
      this.stampTextAfterErase(term, ms);
      return;
    }
    if (start === undefined || active.type === "alternate") {
      this.dropStart();
      return;
    }
    // -1 when the line the batch began on was trimmed away. Then every line that
    // is still in the buffer was written by this batch.
    const from = start.line;
    this.dropStart();
    this.prune();
    const to = active.baseY + active.cursorY;
    // The line the batch started on already has its stamp, from `record` or from
    // an earlier batch that began it. Every line between it and the cursor was
    // first written by this batch. The cursor's own line counts too when the
    // cursor is past column 0, because text was written on it. At column 0 it is
    // an empty row, and it is left for the next batch to stamp.
    const last = active.cursorX > 0 ? to : to - 1;
    for (let line = from + 1; line <= last; line += 1) {
      // The rest of a line that wrapped is not a new line, so it gets no time.
      if (active.getLine?.(line)?.isWrapped === true) {
        continue;
      }
      const marker = term.registerMarker(line - to);
      if (marker !== undefined) {
        this.markers.push({ marker, ms });
      }
    }
  }

  /**
   * The screen was wiped in this batch, so the row the batch started on says
   * nothing about where its text went: the cursor may have been moved home. Every
   * row below the newest stamp that now holds text was written after the wipe,
   * so it gets this batch's time. Blank rows get none.
   */
  private stampTextAfterErase(term: StampTerminal, ms: number): void {
    const active = term.buffer.active;
    this.dropStart();
    this.prune();
    if (active.type === "alternate") {
      return;
    }
    const to = active.baseY + active.cursorY;
    const from = (this.newest()?.line ?? -1) + 1;
    for (let line = from; line <= to; line += 1) {
      const row = active.getLine?.(line);
      const text = row?.translateToString?.(true) ?? "";
      if (row?.isWrapped === true || text.length === 0) {
        continue;
      }
      const marker = term.registerMarker(line - to);
      if (marker !== undefined) {
        this.markers.push({ marker, ms });
      }
    }
  }

  /** The stamps whose lines are still in the terminal, oldest first. */
  live(): Stamp[] {
    this.prune();
    return this.markers.map(({ marker, ms }) => ({ line: marker.line, ms }));
  }

  /**
   * Stamps whose lines fall in `[from, to]`, plus the last stamp before `from`
   * so that `timeForLine` can resolve lines above the first visible stamp. Uses
   * binary search so the cost is O(viewport) instead of O(total markers).
   */
  liveRange(from: number, to: number): Stamp[] {
    this.prune();
    const n = this.markers.length;
    if (n === 0) {
      return [];
    }
    // Binary search for the first marker whose line >= from.
    let lo = 0;
    let hi = n;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.markers[mid]!.marker.line < from) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    // `lo` is the first marker at or past `from`. Include the predecessor so
    // timeForLine has a stamp for lines between it and the first visible one.
    const start = lo > 0 ? lo - 1 : lo;
    const result: Stamp[] = [];
    for (let i = start; i < n; i += 1) {
      const { marker, ms } = this.markers[i]!;
      if (marker.line > to) {
        break;
      }
      result.push({ line: marker.line, ms });
    }
    return result;
  }

  /** How many stamps are alive: each one is an xterm marker, which is what the dev readout shows. */
  liveCount(): number {
    this.prune();
    return this.markers.length;
  }

  /** Releases the marker of the batch start, unless it is also a stamp. */
  private dropStart(): void {
    if (this.start !== undefined && !this.startIsStamp) {
      this.start.dispose();
    }
    this.start = undefined;
    this.startIsStamp = false;
  }

  /** Drops every marker, as when the view is switched and the screen is cleared. */
  clear(): void {
    this.dropStart();
    for (const { marker } of this.markers) {
      marker.dispose();
    }
    this.markers.length = 0;
  }

  private newest(): Stamp | undefined {
    const last = this.markers[this.markers.length - 1];
    return last === undefined ? undefined : { line: last.marker.line, ms: last.ms };
  }

  /** A marker whose line was dropped from the scrollback reports -1. */
  private prune(): void {
    let keep = 0;
    for (const entry of this.markers) {
      if (entry.marker.line >= 0) {
        this.markers[keep] = entry;
        keep += 1;
      }
    }
    this.markers.length = keep;
  }
}
