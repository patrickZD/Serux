import { describe, expect, it } from "vitest";

import typedSession from "../../../tests/fixtures/screen/typed-session.json";
import type { ExportSession, RecordApi, RecordLine } from "../export/api";
import { MAX_SELECTION_ROWS, locateSelection, matchRange, normalizeRecord, searchPattern, searchQuery, selectionRows, toRefs, type ReferenceCard, checkQuote, quoteCard, sameCard } from "./references";

const CONN = "serial:COM5";

function line(n: number, text: string, time = "2026-11-23T10:00:00.000+08:00", dir: "rx" | "tx" = "rx"): RecordLine {
  return { line: n, time, dir, text };
}

/** A record of lines at `10:00:SS`, one second apart, all received. */
function record(texts: string[]): RecordLine[] {
  return texts.map((text, n) => line(n, text, `2026-11-23T10:00:${String(n).padStart(2, "0")}.000+08:00`));
}

const SESSION: ExportSession = {
  sessionName: "s1",
  deviceId: "thor",
  deviceName: "Thor",
  startedAt: "2026-11-23T09:59:00+08:00",
  inUse: true,
  connections: [{ id: CONN, kind: "serial", displayName: "COM5", defaultFileName: "x.log" }],
};

/** A fake `RecordApi` over `lines`; `search` is literal and case-insensitive like the real one. */
function fakeRecords(lines: RecordLine[], sessions: ExportSession[] = [SESSION]) {
  const calls: string[] = [];
  const api: RecordApi & { calls: string[] } = {
    calls,
    list: async () => sessions,
    search: async (session, connection, query, options) => {
      calls.push(`search:${query}:${JSON.stringify(options)}`);
      const hits = options.regex
        ? lines.filter((l) => new RegExp(query, "i").test(l.text))
        : lines.filter((l) => l.text.toLowerCase().includes(query.toLowerCase()));
      return { hits: hits.slice(0, 200), truncated: hits.length > 200 };
    },
    window: async (session, connection, from, count, options) => {
      calls.push(`window:${from}:${count}:${JSON.stringify(options)}`);
      return lines.filter((l) => l.line >= from).slice(0, Math.min(count, 200));
    },
  };
  return api;
}

/** The screen lines of `tests/fixtures/screen/typed-session.json`, as the backend returns them. */
function screenLines(): RecordLine[] {
  return typedSession.screen.map((s) => ({ line: s.line, span: s.span, time: s.time, dir: s.dir === "tx" ? "tx" : "rx", text: s.text }));
}

describe("selectionRows", () => {
  it("splits lines and drops blank rows at both ends, keeps inner ones", () => {
    expect(selectionRows("\n  a \n\nb\n\n\n")).toEqual(["a", "", "b"]);
    expect(selectionRows("a\r\nb")).toEqual(["a", "b"]);
    expect(selectionRows("   \n\n")).toEqual([]);
  });
});

describe("searchQuery", () => {
  it("is the first non-empty row, trimmed, at most 200 characters", () => {
    expect(searchQuery(["", "  hello  ", "x"])).toBe("hello");
    expect(searchQuery(["a".repeat(300)])).toHaveLength(200);
  });
});

describe("normalizeRecord", () => {
  it("drops color escapes as the record writes them and folds white space", () => {
    expect(normalizeRecord("\\x1B[0;32mOK\\x1B[0m   done\t.")).toBe("OK done .");
  });
});

// A bash session over serial, typed key by key, as `record_window` with `screen: true`
// returns it. The Rust tests check these rows against the real reader (DESIGN.md 4.14.7).
describe("a session typed over serial, read as screen lines", () => {
  const rows = (...texts: string[]) => texts.join("\n");
  const TYPED = "user@ubuntu:~$ ip -br a";
  const LO = "lo               UNKNOWN        127.0.0.1/8 ::1/128";
  const ETH0 = "eth0             UP             192.0.2.10/24 2001:db8::10/64";
  const WLAN = ["wlan                 8429568  0", "cfg80211              946176  1 wlan", "wlan_cnss_core_pcie   442368  11 wlan"];

  it("asks the backend for screen lines, in the search and in the window", async () => {
    const api = fakeRecords(screenLines());
    await locateSelection(api, CONN, WLAN[1] ?? "", null);
    expect(api.calls[0]).toContain('"screen":true');
    expect(api.calls[1]).toMatch(/^window:33:200:\{"screen":true\}$/);
  });

  it("locates three grep rows whose record lines end in a carriage return", async () => {
    const out = await locateSelection(fakeRecords(screenLines()), CONN, rows(...WLAN), null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 32, count: 3, lines: WLAN } });
  });

  it("locates a selection that starts on a typed command line, over every record line it covers", async () => {
    const out = await locateSelection(fakeRecords(screenLines()), CONN, rows(TYPED, LO, ETH0), null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 0, count: 29, lines: [TYPED, LO, ETH0] } });
    expect(out.ok && out.card.toTime).toBe("2026-11-23T10:00:27.000+08:00");
  });

  it("locates a typed command row on its own", async () => {
    const out = await locateSelection(fakeRecords(screenLines()), CONN, TYPED, null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 0, count: 27, lines: [TYPED] } });
  });

  it("locates a typed command row between output rows", async () => {
    const selected = rows("192.0.2.10/24 2001:db8::10/64", "user@ubuntu:~$ lsmod | grep wlan", "wlan  8429568");
    const out = await locateSelection(fakeRecords(screenLines()), CONN, selected, null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 28, count: 5 } });
  });

  it("still makes no card when a row differs from the screen line", async () => {
    const selected = rows(WLAN[1] ?? "", "wlan_cnss_core_pcie   442368  12 wlan");
    expect(await locateSelection(fakeRecords(screenLines()), CONN, selected, null)).toEqual({ ok: false, reason: "mismatch" });
  });
});

describe("a prompt the shell draws in colour, as the record keeps it", () => {
  // Ubuntu's default prompt: a window title, then green user@host, blue path.
  const PROMPT =
    "\\x1B[?2004h\\x1B]0;user@ubuntu: ~\\x07\\x1B[01;32muser@ubuntu\\x1B[00m:\\x1B[01;34m~\\x1B[00m$ ip -br a";

  it("drops a window title as well as colours", () => {
    expect(normalizeRecord(PROMPT)).toBe("user@ubuntu:~$ ip -br a");
  });

  it("is found by a pattern that lets escapes sit between the words, and by nothing plainer", () => {
    const re = new RegExp(searchPattern(["user@ubuntu:~$ ip -br a"]), "i");
    expect(re.test(PROMPT)).toBe(true);
    expect(re.test("user@ubuntu:~$ ls")).toBe(false);
    expect(PROMPT.toLowerCase().includes("user@ubuntu:~$ ip -br a")).toBe(false);
  });

  it("the pattern stays inside the limit of the search and does not read a dot as any character", () => {
    const long = searchPattern(["a".repeat(150) + " b.c " + "d".repeat(150)]);
    expect(long.length).toBeLessThanOrEqual(1000);
    const re = new RegExp(searchPattern(["a.b"]), "i");
    expect(re.test("axb")).toBe(false);
    expect(re.test("a.b")).toBe(true);
  });
});

describe("matchRange", () => {
  it("counts the record lines up to the last matched row", () => {
    expect(matchRange(["a", "b"], record(["a", "b", "c"]))).toBe(2);
  });

  it("skips typed (tx) lines between received ones and counts them", () => {
    const lines = [line(0, "a"), line(1, "ls", undefined, "tx"), line(2, "b")];
    expect(matchRange(["a", "b"], lines)).toBe(3);
  });

  it("does not match when one row differs, or the window is too short", () => {
    expect(matchRange(["a", "x"], record(["a", "b"]))).toBeNull();
    expect(matchRange(["a", "b", "c"], record(["a", "b"]))).toBeNull();
  });

  it("needs an inner blank row to be a blank record line", () => {
    expect(matchRange(["a", "", "b"], record(["a", "", "b"]))).toBe(3);
    expect(matchRange(["a", "", "b"], record(["a", "b"]))).toBeNull();
  });

  it("does not start on a typed line", () => {
    expect(matchRange(["ls"], [line(0, "ls", undefined, "tx")])).toBeNull();
  });

  it("counts every record line a screen line covers", () => {
    const lines = [{ ...line(0, "$ ls"), span: 7 }, line(7, "file")];
    expect(matchRange(["$ ls", "file"], lines)).toBe(8);
    expect(matchRange(["$ ls"], lines)).toBe(7);
  });
});

describe("locateSelection", () => {
  it("finds a unique hit and fills the card from the record, not from the clock", async () => {
    const api = fakeRecords(record(["boot", "Error: timeout", "retry 2", "done"]));
    const out = await locateSelection(api, CONN, "Error: timeout\nretry 2\n", null);
    expect(out.ok).toBe(true);
    if (!out.ok) {
      return;
    }
    expect(out.card).toMatchObject({
      deviceId: "thor",
      deviceName: "Thor",
      connection: CONN,
      fromLine: 1,
      count: 2,
      fromTime: "2026-11-23T10:00:01.000+08:00",
      toTime: "2026-11-23T10:00:02.000+08:00",
      lines: ["Error: timeout", "retry 2"],
      bytes: "Error: timeout\nretry 2".length,
    });
    expect(api.calls[0]).toContain('"caseSensitive":false,"wholeWord":false,"regex":true');
  });

  // AC-178: the maintainer selected a path in the middle of a row and got "cannot locate".
  it("locates a selection that is only a piece in the middle of one row", async () => {
    const api = fakeRecords(
      record(["boot", "[  1.2] loading /usr/lib/firmware/nvidia/tegra.bin now", "done"]),
    );
    const out = await locateSelection(api, CONN, "/usr/lib/firmware/nvidia/tegra.bin", null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 1, count: 1 } });
    if (out.ok) {
      // The card quotes the whole record line, not the clipped piece.
      expect(out.card.lines).toEqual(["[  1.2] loading /usr/lib/firmware/nvidia/tegra.bin now"]);
    }
  });

  it("locates a piece after Chinese text in a row", async () => {
    const api = fakeRecords(record(["启动完成", "加载固件 /lib/firmware/a.bin 成功"]));
    const out = await locateSelection(api, CONN, "/lib/firmware/a.bin", null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 1, count: 1 } });
  });

  it("locates rows where the first is the tail of a line and the last is the head of a line", async () => {
    const api = fakeRecords(record(["boot", "eth0: link down, retry in 3s", "eth0: link up", "eth0: carrier lost again"]));
    const out = await locateSelection(api, CONN, "retry in 3s\neth0: link up\neth0: carrier", null);
    expect(out).toMatchObject({ ok: true, card: { fromLine: 1, count: 3 } });
  });

  it("does not take a middle row that is only part of a line", async () => {
    const api = fakeRecords(record(["a start", "mid line extra", "end b"]));
    const out = await locateSelection(api, CONN, "start\nmid line\nend", null);
    expect(out).toEqual({ ok: false, reason: "mismatch" });
  });

  it("counts bytes as UTF-8", async () => {
    const api = fakeRecords(record(["温度 高"]));
    const out = await locateSelection(api, CONN, "温度 高", null);
    expect(out.ok && out.card.bytes).toBe(new TextEncoder().encode("温度 高").length);
  });

  it("with several hits picks the one whose time is nearest the selection", async () => {
    const api = fakeRecords(record(["ping ok", "x", "ping ok", "y", "ping ok"]));
    const at = Date.parse("2026-11-23T10:00:02.300+08:00");
    const out = await locateSelection(api, CONN, "ping ok", at);
    expect(out.ok && out.card.fromLine).toBe(2);
  });

  it("with several verified hits and no time does not guess", async () => {
    const api = fakeRecords(record(["ping ok", "x", "ping ok"]));
    expect(await locateSelection(api, CONN, "ping ok", null)).toEqual({ ok: false, reason: "ambiguous" });
  });

  it("takes a later hit when the nearest one does not match the following rows", async () => {
    const api = fakeRecords(record(["a", "b", "x", "a", "c"]));
    const at = Date.parse("2026-11-23T10:00:02.000+08:00");
    const out = await locateSelection(api, CONN, "a\nb", at);
    expect(out.ok && out.card.fromLine).toBe(0);
  });

  it("does not make a card when the window does not match", async () => {
    const api = fakeRecords(record(["a", "b"]));
    expect(await locateSelection(api, CONN, "a\nzzz", null)).toEqual({ ok: false, reason: "mismatch" });
  });

  it("does not make a card when nothing is found", async () => {
    const api = fakeRecords(record(["a"]));
    expect(await locateSelection(api, CONN, "nope", null)).toEqual({ ok: false, reason: "no_hit" });
  });

  it("does not guess when more lines matched than the search lists", async () => {
    const api = fakeRecords(record(Array.from({ length: 250 }, () => "same")));
    expect(await locateSelection(api, CONN, "same", 0)).toEqual({ ok: false, reason: "too_many" });
  });

  it("has no card without a session in use for the connection", async () => {
    const api = fakeRecords(record(["a"]), [{ ...SESSION, inUse: false }]);
    expect(await locateSelection(api, CONN, "a", null)).toEqual({ ok: false, reason: "no_session" });
    const other = fakeRecords(record(["a"]), [{ ...SESSION, connections: [] }]);
    expect(await locateSelection(other, CONN, "a", null)).toEqual({ ok: false, reason: "no_session" });
  });

  it("refuses a selection of more rows than a window holds, without asking the backend", async () => {
    const api = fakeRecords(record(["a"]));
    const rows = Array.from({ length: MAX_SELECTION_ROWS + 1 }, (_, n) => `r${n}`).join("\n");
    expect(await locateSelection(api, CONN, rows, null)).toEqual({ ok: false, reason: "too_long" });
    expect(api.calls).toEqual([]);
  });

  it("accepts exactly the most rows a window holds", async () => {
    const texts = Array.from({ length: MAX_SELECTION_ROWS }, (_, n) => `r${n}`);
    const api = fakeRecords(record(texts));
    const out = await locateSelection(api, CONN, texts.join("\n"), null);
    expect(out.ok && out.card.count).toBe(MAX_SELECTION_ROWS);
  });

  it("has no card for an empty selection", async () => {
    const api = fakeRecords(record(["a"]));
    expect(await locateSelection(api, CONN, " \n ", null)).toEqual({ ok: false, reason: "empty" });
  });

  it("ignores a hit on a typed line when the selection is output", async () => {
    const lines = [line(0, "reboot", undefined, "tx"), line(1, "reboot"), line(2, "rebooting")];
    const out = await locateSelection(fakeRecords(lines), CONN, "reboot\nrebooting", null);
    expect(out.ok && out.card.fromLine).toBe(1);
  });

  it("is not fooled by a backend that fails", async () => {
    const api = fakeRecords(record(["a"]));
    api.search = async () => {
      throw new Error("boom");
    };
    expect(await locateSelection(api, CONN, "a", null)).toEqual({ ok: false, reason: "failed" });
  });
});

describe("toRefs", () => {
  it("sends connection, first line and count only; no text", () => {
    const card = { id: "k", connection: CONN, fromLine: 4, count: 2, lines: ["secret-ish"] } as unknown as ReferenceCard;
    expect(toRefs([card])).toEqual([{ connection: CONN, fromLine: 4, count: 2 }]);
  });

  it("carries the device the card belongs to, so a send from another tab reads the right record", () => {
    const card = { id: "k", deviceId: "thor", connection: CONN, fromLine: 4, count: 2 } as unknown as ReferenceCard;
    expect(toRefs([card])).toEqual([{ device: "thor", connection: CONN, fromLine: 4, count: 2 }]);
  });
});

// DESIGN.md 4.17.4 (v0.2.5): a local terminal has no record, so its card carries the text.
describe("quote cards", () => {
  it("are made from the selected text, with the tab name and the line count", () => {
    const card = quoteCard("pty:pwsh-1", "Local pwsh", "TcpTestSucceeded : False\nPingSucceeded : True\n");

    expect(card.quote).toEqual({ label: "Local pwsh", text: "TcpTestSucceeded : False\nPingSucceeded : True\n" });
    expect(card.connection).toBe("pty:pwsh-1");
    expect(card.count).toBe(2);
    expect(card.lines).toEqual(["TcpTestSucceeded : False", "PingSucceeded : True"]);
    expect(card.firstRow).toBe("TcpTestSucceeded : False");
    expect(card.deviceId).toBeUndefined();
    expect(card.bytes).toBe(new TextEncoder().encode(card.quote?.text ?? "").length);
  });

  it("go to the backend as the text and the tab name, and nothing else", () => {
    const card = quoteCard("pty:pwsh-1", "Local pwsh", "x");

    expect(toRefs([card])).toEqual([{ kind: "text", label: "Local pwsh", text: "x" }]);
  });

  it("keep their place among record cards", () => {
    const record = { ...quoteCard("x", "y", "z"), quote: undefined, connection: "com:a", fromLine: 3, count: 1 };
    const quoted = quoteCard("pty:pwsh-1", "Local pwsh", "q");

    expect(toRefs([quoted, record])).toEqual([
      { kind: "text", label: "Local pwsh", text: "q" },
      { connection: "com:a", fromLine: 3, count: 1 },
    ]);
  });

  it("are refused when empty, over 200 lines or over 64 KB", () => {
    expect(checkQuote("hello")).toBeNull();
    expect(checkQuote("  \n \n")).toBe("empty");
    expect(checkQuote(Array(201).fill("x").join("\n"))).toBe("too_long");
    expect(checkQuote(Array(200).fill("x").join("\n"))).toBeNull();
    expect(checkQuote("x".repeat(64 * 1024 + 1))).toBe("too_big");
    expect(checkQuote("x".repeat(64 * 1024))).toBeNull();
  });

  it("count a CR LF as one line break and leave out a last empty line", () => {
    expect(quoteCard("p", "L", "a\r\nb\r\n").count).toBe(2);
  });

  it("are the same card when the tab name and the text are the same", () => {
    const a = quoteCard("pty:pwsh-1", "Local pwsh", "x");
    const b = quoteCard("pty:pwsh-1", "Local pwsh", "x");
    const other = quoteCard("pty:pwsh-1", "Local pwsh", "y");

    expect(sameCard(a, b)).toBe(true);
    expect(sameCard(a, other)).toBe(false);
    expect(sameCard(a, quoteCard("pty:cmd-2", "Local cmd", "x"))).toBe(false);
  });

  it("are never the same as a record card", () => {
    const quoted = quoteCard("com:a", "L", "x");
    const record = { ...quoted, quote: undefined };

    expect(sameCard(quoted, record)).toBe(false);
  });
});
