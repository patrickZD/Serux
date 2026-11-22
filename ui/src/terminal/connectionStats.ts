import type { ConnectionStatus } from "../ssh/api";

/** What the status bar shows about one connection (DESIGN.md 3.1.15). */
export interface ConnectionStats {
  rxBytes: number;
  txBytes: number;
  /** Host time the status last became connected, or null when it is not connected. */
  connectedSinceMs: number | null;
  cols: number | null;
  rows: number | null;
}

const EMPTY: ConnectionStats = {
  rxBytes: 0,
  txBytes: 0,
  connectedSinceMs: null,
  cols: null,
  rows: null,
};

/**
 * Counters per connection, kept outside React state: bytes arrive many times a
 * second (ADR-0013), and the status bar reads them on a timer.
 */
export class StatsStore {
  private readonly byId = new Map<string, ConnectionStats>();

  of(id: string): ConnectionStats {
    return this.byId.get(id) ?? EMPTY;
  }

  private update(id: string, change: Partial<ConnectionStats>): void {
    this.byId.set(id, { ...this.of(id), ...change });
  }

  /** Not called with the HEX dump's size: that is not the device's bytes. */
  rx(id: string, bytes: number): void {
    this.update(id, { rxBytes: this.of(id).rxBytes + bytes });
  }

  tx(id: string, bytes: number): void {
    this.update(id, { txBytes: this.of(id).txBytes + bytes });
  }

  noteStatus(id: string, status: ConnectionStatus, nowMs: number): void {
    const before = this.of(id).connectedSinceMs;
    if (status === "connected") {
      this.update(id, { connectedSinceMs: before ?? nowMs });
    } else if (before !== null) {
      this.update(id, { connectedSinceMs: null });
    }
  }

  size(id: string, cols: number, rows: number): void {
    this.update(id, { cols, rows });
  }

  forget(id: string): void {
    this.byId.delete(id);
  }
}

/** `86 B`, `12.4 KB`, `5.5 MB` (1024 steps). */
export function formatBytes(n: number): string {
  if (n < 1024) {
    return `${n} B`;
  }
  if (n < 1024 * 1024) {
    return `${(n / 1024).toFixed(1)} KB`;
  }
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

/** `12:41` under an hour, `1:00:00` from an hour on. */
export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const s = total % 60;
  const m = Math.floor(total / 60) % 60;
  const h = Math.floor(total / 3600);
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${two(m)}:${two(s)}`;
}
