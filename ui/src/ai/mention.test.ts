import { describe, expect, it, vi, type Mock } from "vitest";

import type { ExportSession, RecordLine } from "../export/api";
import {
  CONTEXT_CONFIRM_BYTES,
  estimateBytes,
  mentionAt,
  quoteRange,
  quoteRecent,
  stripMention,
  type MentionApi,
} from "./mention";
import type { ReferenceCard } from "./references";

const session: ExportSession = {
  sessionName: "20261122-100000-thor-a",
  deviceId: "thor-a",
  deviceName: "Thor A",
  startedAt: "2026-11-22T10:00:00+08:00",
  inUse: true,
  connections: [{ id: "ssh:lab", kind: "ssh", displayName: "lab", defaultFileName: "x.log" }],
};

function lines(from: number, count: number): RecordLine[] {
  return Array.from({ length: count }, (_, i) => ({
    line: from + i,
    time: `2026-11-22T10:00:${String(i % 60).padStart(2, "0")}.000+08:00`,
    dir: "rx" as const,
    text: `row ${from + i}`,
  }));
}

function api(span: { from: number; count: number }): MentionApi & { window: Mock<MentionApi["window"]> } {
  return {
    list: async () => [session],
    window: vi.fn(async (_s: string, _c: string, from: number, count: number) => lines(from, Math.min(count, span.count))),
    tail: async () => span,
    range: async () => span,
  };
}

describe("mentionAt", () => {
  it("opens on an @ at the start, after a space, or after punctuation", () => {
    expect(mentionAt("@", 1)).toEqual({ start: 0, query: "" });
    expect(mentionAt("look at @", 9)).toEqual({ start: 8, query: "" });
    expect(mentionAt("(@", 2)).toEqual({ start: 1, query: "" });
    expect(mentionAt("中文@", 3)).toBeNull();
  });

  it("does not open after a letter or digit, so an address stays text", () => {
    expect(mentionAt("a@b", 2)).toBeNull();
    expect(mentionAt("mail me at fae@lab.example", 26)).toBeNull();
    expect(mentionAt("x9@", 3)).toBeNull();
  });

  it("carries the word typed after the @ and closes at a space", () => {
    expect(mentionAt("@ssh", 4)).toEqual({ start: 0, query: "ssh" });
    expect(mentionAt("@ssh more", 9)).toBeNull();
    expect(mentionAt("@ssh more", 4)).toEqual({ start: 0, query: "ssh" });
  });
});

describe("stripMention", () => {
  it("removes the @ and the word after it and puts the cursor where it was", () => {
    expect(stripMention("why @ssh now", 8, 4)).toEqual({ draft: "why  now", cursor: 4 });
    expect(stripMention("@", 1, 0)).toEqual({ draft: "", cursor: 0 });
  });
});

describe("quoteRecent", () => {
  it("makes a card of the last N lines with their numbers, times and size", async () => {
    const a = api({ from: 150, count: 50 });

    const got = await quoteRecent(a, session, "ssh:lab", 50);

    expect(got.ok).toBe(true);
    if (got.ok) {
      expect(got.card).toMatchObject({
        deviceId: "thor-a",
        deviceName: "Thor A",
        connection: "ssh:lab",
        fromLine: 150,
        count: 50,
        fromTime: "2026-11-22T10:00:00.000+08:00",
      });
      expect(got.card.toTime).toBe("2026-11-22T10:00:49.000+08:00");
      expect(got.card.bytes).toBe(new TextEncoder().encode(got.card.lines.join("\n")).length);
      expect(got.card.lines[0]).toBe("row 150");
    }
    expect(a.window).toHaveBeenCalledWith(session.sessionName, "ssh:lab", 150, 50);
  });

  it("refuses more than 200 lines without reading any", async () => {
    const a = api({ from: 0, count: 500 });

    expect(await quoteRecent(a, session, "ssh:lab", 201)).toEqual({ ok: false, reason: "too_long" });
    expect(a.window).not.toHaveBeenCalled();
  });

  it("says empty when the record has no lines", async () => {
    const a = api({ from: 0, count: 0 });

    expect(await quoteRecent(a, session, "ssh:lab", 50)).toEqual({ ok: false, reason: "empty" });
  });

  it("says failed when the backend cannot read the record", async () => {
    const a = { ...api({ from: 0, count: 1 }), tail: async () => Promise.reject(new Error("x")) };

    expect(await quoteRecent(a, session, "ssh:lab", 50)).toEqual({ ok: false, reason: "failed" });
  });
});

describe("quoteRange", () => {
  it("makes a card of the lines between two times", async () => {
    const a = api({ from: 10, count: 4 });

    const got = await quoteRange(a, session, "ssh:lab", 1000, 2000);

    expect(got.ok && got.card.fromLine).toBe(10);
    expect(got.ok && got.card.count).toBe(4);
  });

  it("refuses a range of more than 200 lines without reading any", async () => {
    const a = api({ from: 0, count: 201 });

    expect(await quoteRange(a, session, "ssh:lab", 1, 2)).toEqual({ ok: false, reason: "too_long" });
    expect(a.window).not.toHaveBeenCalled();
  });

  it("refuses a missing or reversed time without asking the backend", async () => {
    const a = api({ from: 0, count: 5 });
    const range = vi.spyOn(a, "range");

    expect(await quoteRange(a, session, "ssh:lab", Number.NaN, 2)).toEqual({ ok: false, reason: "bad_time" });
    expect(await quoteRange(a, session, "ssh:lab", 5, 2)).toEqual({ ok: false, reason: "bad_time" });
    expect(range).not.toHaveBeenCalled();
  });

  it("says empty when no line falls inside", async () => {
    const a = api({ from: 0, count: 0 });

    expect(await quoteRange(a, session, "ssh:lab", 1, 2)).toEqual({ ok: false, reason: "empty" });
  });
});

describe("estimateBytes", () => {
  it("is the typed words plus the cards, counted in UTF-8 bytes", () => {
    const card = { bytes: 100 } as ReferenceCard;

    expect(estimateBytes("你好", [card, card])).toBe(6 + 200);
    expect(estimateBytes("", [])).toBe(0);
  });

  it("uses a limit of 32 KiB, the value in spec.md", () => {
    expect(CONTEXT_CONFIRM_BYTES).toBe(32 * 1024);
  });
});
