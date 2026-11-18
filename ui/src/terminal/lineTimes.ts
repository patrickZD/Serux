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
    readonly active: { readonly baseY: number; readonly cursorY: number; readonly type: "normal" | "alternate" };
  };
  registerMarker(cursorYOffset?: number): StampMarker | undefined;
}

export class FrameStamps {
  private readonly markers: Array<{ marker: StampMarker; ms: number }> = [];

  /** Call before writing a batch. `ms` is the host time of its first chunk. */
  record(term: StampTerminal, ms: number): void {
    const active = term.buffer.active;
    // The alternate screen (vim, htop, menuconfig) redraws rows over and over, so
    // a time on a row means nothing there.
    if (active.type === "alternate") {
      return;
    }
    this.prune();
    if (!needsStamp(this.newest(), active.baseY + active.cursorY)) {
      return;
    }
    const marker = term.registerMarker(0);
    if (marker !== undefined) {
      this.markers.push({ marker, ms });
    }
  }

  /** The stamps whose lines are still in the terminal, oldest first. */
  live(): Stamp[] {
    this.prune();
    return this.markers.map(({ marker, ms }) => ({ line: marker.line, ms }));
  }

  /** Drops every marker, as when the view is switched and the screen is cleared. */
  clear(): void {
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
