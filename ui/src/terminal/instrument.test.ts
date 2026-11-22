import { describe, expect, it, vi } from "vitest";

import { StatsStore } from "./connectionStats";
import type { ByteSink, TerminalConnection } from "./channel";
import { instrumentAttach } from "./instrument";
import type { AttachConnection } from "./TerminalPanel";

function setup(hex = false) {
  const stats = new StatsStore();
  let sink: ByteSink = () => {};
  const inner: TerminalConnection = {
    input: vi.fn(async () => {}),
    paste: vi.fn(async () => true),
    resize: vi.fn(async () => {}),
    setView: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
  };
  const attach: AttachConnection = async (_id, s) => {
    sink = s;
    return { connection: inner, truncated: false };
  };
  const seen: number[] = [];
  const wrapped = instrumentAttach(attach, "a", stats, () => hex, () => 5000);
  return { stats, inner, seen, take: () => wrapped("a", (b) => seen.push(b.length)), push: (b: Uint8Array) => sink(b, 1) };
}

describe("instrumentAttach (DESIGN.md 3.1.15)", () => {
  it("counts received bytes and still delivers them", async () => {
    const t = setup();
    await t.take();
    t.push(new Uint8Array(10));
    t.push(new Uint8Array(4));
    expect(t.stats.of("a")).toMatchObject({ rxBytes: 14, lastRxAtMs: 5000 });
    expect(t.seen).toEqual([10, 4]);
  });

  it("does not count the HEX dump as received bytes but notes that data came", async () => {
    const t = setup(true);
    await t.take();
    t.push(new Uint8Array(30));
    expect(t.stats.of("a")).toMatchObject({ rxBytes: 0, lastRxAtMs: 5000 });
  });

  it("counts typed bytes and passes them on", async () => {
    const t = setup();
    const { connection } = await t.take();
    await connection.input(new Uint8Array([1, 2, 3]));
    expect(t.stats.of("a").txBytes).toBe(3);
    expect(t.inner.input).toHaveBeenCalledTimes(1);
  });

  it("counts pasted text only when the backend sent it", async () => {
    const t = setup();
    const { connection } = await t.take();
    await connection.paste("héllo");
    expect(t.stats.of("a").txBytes).toBe(6);

    vi.mocked(t.inner.paste).mockResolvedValueOnce(false);
    await connection.paste("abc");
    expect(t.stats.of("a").txBytes).toBe(6);
  });

  it("records the terminal size", async () => {
    const t = setup();
    const { connection } = await t.take();
    await connection.resize(32, 120);
    expect(t.stats.of("a")).toMatchObject({ cols: 120, rows: 32 });
  });

  it("keeps the other commands of the connection", async () => {
    const t = setup();
    const { connection } = await t.take();
    await connection.setView({ kind: "hex" });
    await connection.close();
    expect(t.inner.setView).toHaveBeenCalledWith({ kind: "hex" });
    expect(t.inner.close).toHaveBeenCalled();
  });
});
