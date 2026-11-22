import { describe, expect, it } from "vitest";

import { StatsStore, formatBytes, formatDuration } from "./connectionStats";

describe("formatBytes", () => {
  it("uses B, KB and MB", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(86)).toBe("86 B");
    expect(formatBytes(1023)).toBe("1023 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(12_700)).toBe("12.4 KB");
    expect(formatBytes(1024 * 1024)).toBe("1.0 MB");
    expect(formatBytes(5 * 1024 * 1024 + 512 * 1024)).toBe("5.5 MB");
  });
});

describe("formatDuration", () => {
  it("is mm:ss under an hour and h:mm:ss after", () => {
    expect(formatDuration(0)).toBe("00:00");
    expect(formatDuration(12 * 60_000 + 41_000)).toBe("12:41");
    expect(formatDuration(3_600_000)).toBe("1:00:00");
    expect(formatDuration(26 * 3_600_000 + 5 * 60_000 + 9_000)).toBe("26:05:09");
  });

  it("never shows a negative time", () => {
    expect(formatDuration(-5000)).toBe("00:00");
  });
});

describe("StatsStore", () => {
  it("starts empty", () => {
    const s = new StatsStore().of("a");
    expect(s).toMatchObject({ rxBytes: 0, txBytes: 0, connectedSinceMs: null, cols: null, rows: null });
  });

  it("adds up received and sent bytes per connection", () => {
    const store = new StatsStore();
    store.rx("a", 10);
    store.rx("a", 5);
    store.tx("a", 3);
    store.rx("b", 1);
    expect(store.of("a")).toMatchObject({ rxBytes: 15, txBytes: 3 });
    expect(store.of("b").rxBytes).toBe(1);
  });

  it("starts the connected time at the first connected status and not again while it stays", () => {
    const store = new StatsStore();
    store.noteStatus("a", "connecting", 100);
    expect(store.of("a").connectedSinceMs).toBeNull();
    store.noteStatus("a", "connected", 200);
    store.noteStatus("a", "connected", 900);
    expect(store.of("a").connectedSinceMs).toBe(200);
  });

  it("restarts the connected time after a drop", () => {
    const store = new StatsStore();
    store.noteStatus("a", "connected", 200);
    store.noteStatus("a", "reconnecting", 500);
    expect(store.of("a").connectedSinceMs).toBeNull();
    store.noteStatus("a", "connected", 800);
    expect(store.of("a").connectedSinceMs).toBe(800);
  });

  it("records the terminal size and forgets a closed connection", () => {
    const store = new StatsStore();
    store.size("a", 120, 32);
    expect(store.of("a")).toMatchObject({ cols: 120, rows: 32 });
    store.forget("a");
    expect(store.of("a").cols).toBeNull();
  });
});
