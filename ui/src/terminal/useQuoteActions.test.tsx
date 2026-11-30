import { act, renderHook } from "@testing-library/react";
import type { Terminal } from "@xterm/xterm";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ReferenceCard } from "../ai/references";
import type { ExportSession, RecordApi, RecordLine } from "../export/api";
import { initI18n } from "../i18n";
import { useQuoteActions } from "./useQuoteActions";

const CONN = "serial:COM5";

const SESSION: ExportSession = {
  sessionName: "s1",
  deviceId: "thor",
  deviceName: "Thor",
  startedAt: "2026-11-25T09:59:00+08:00",
  inUse: true,
  connections: [{ id: CONN, kind: "serial", displayName: "COM5", defaultFileName: "x.log" }],
};

function lines(texts: string[]): RecordLine[] {
  return texts.map((text, line) => ({ line, time: "2026-11-25T10:00:00.000+08:00", dir: "rx" as const, text }));
}

function api(over: Partial<RecordApi> & { rows?: RecordLine[] } = {}): RecordApi {
  const rows = over.rows ?? [];
  return {
    list: async () => [SESSION],
    search: async (_s, _c, query, options) => ({
      hits: rows.filter((l) =>
        options.regex ? new RegExp(query, "i").test(l.text) : l.text.toLowerCase().includes(query.toLowerCase()),
      ),
      truncated: false,
    }),
    window: async (_s, _c, from, count) => rows.filter((l) => l.line >= from).slice(0, count),
    ...over,
  };
}

function setup(records: RecordApi, text: string) {
  const setHint = vi.fn();
  const onReference = vi.fn<(card: ReferenceCard, focusInput: boolean) => void>();
  const term = { clearSelection: vi.fn() } as unknown as Terminal;
  const { result } = renderHook(() =>
    useQuoteActions({
      termRef: { current: term },
      connectionId: CONN,
      records,
      recording: true,
      stamps: [],
      selection: { text, firstLine: 0 } as never,
      onReference,
      setHint,
      hide: vi.fn(),
      note: vi.fn(),
    }),
  );
  return { result, setHint, onReference };
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

describe("useQuoteActions (AC-178)", () => {
  it("makes a card from a path selected in the middle of a serial row, instead of 'cannot place'", async () => {
    const rows = lines(["root@thor:~# ls", "drwxr-xr-x 2 root root 4096 Nov 25 /opt/serux/firmware/v3 ok"]);
    const { result, setHint, onReference } = setup(api({ rows }), "/opt/serux/firmware/v3");
    await act(async () => result.current.ask());
    expect(setHint).not.toHaveBeenCalled();
    expect(onReference).toHaveBeenCalledTimes(1);
    expect(onReference.mock.calls[0]?.[0]).toMatchObject({ fromLine: 1, count: 1 });
  });

  it("says the text is not in the record when nothing matches", async () => {
    const { result, setHint } = setup(api({ rows: lines(["other"]) }), "missing text");
    await act(async () => result.current.ask());
    expect(setHint).toHaveBeenCalledWith("This text is not in the session record");
  });

  it("says the rows do not line up when the first row is found but the next one differs", async () => {
    const { result, setHint, onReference } = setup(api({ rows: lines(["boot", "Error: timeout", "retry 2"]) }), "Error: timeout\nretry 3");
    await act(async () => result.current.ask());
    expect(setHint).toHaveBeenCalledWith("Found in the session record, but the rows do not line up");
    expect(onReference).not.toHaveBeenCalled();
  });

  it("keeps the general sentence when the connection is not being recorded", async () => {
    const { result, setHint } = setup(api({ list: async () => [{ ...SESSION, inUse: false }] }), "abc");
    await act(async () => result.current.ask());
    expect(setHint).toHaveBeenCalledWith("Cannot place this selection in the session record");
  });

  it("says there are too many matches, in its own words", async () => {
    const rows = lines(["ok 1", "ok 2"]);
    const { result, setHint } = setup(
      api({ rows, search: async () => ({ hits: rows, truncated: true }) }),
      "ok",
    );
    await act(async () => result.current.ask());
    expect(setHint.mock.calls[0]?.[0]).toMatch(/too many times/);
  });

  it("says the record could not be read when the backend fails", async () => {
    const { result, setHint } = setup(
      api({
        list: async () => {
          throw new Error("io");
        },
      }),
      "abc",
    );
    await act(async () => result.current.ask());
    expect(setHint.mock.calls[0]?.[0]).toMatch(/Could not read the session record/);
  });
});

describe("useQuoteActions with an inline chat (AC-177)", () => {
  function inlineSetup(over: { localLabel?: string; text?: string } = {}) {
    const onReference = vi.fn<(card: ReferenceCard, focusInput: boolean) => void>();
    const onInline = vi.fn<(card: ReferenceCard, endLine: number) => void>();
    const hide = vi.fn();
    const term = { clearSelection: vi.fn() } as unknown as Terminal;
    const rows = lines(["root@thor:~# ls", "drwxr-xr-x 2 root root 4096 ok"]);
    const { result } = renderHook(() =>
      useQuoteActions({
        termRef: { current: term },
        connectionId: CONN,
        records: api({ rows }),
        recording: true,
        localLabel: over.localLabel,
        stamps: [],
        selection: { text: over.text ?? "drwxr-xr-x 2 root root 4096 ok", firstLine: 1, lastLine: 4 } as never,
        onReference,
        onInline,
        setHint: vi.fn(),
        hide,
        note: vi.fn(),
      }),
    );
    return { result, onReference, onInline, hide, term };
  }

  it("Ask AI opens the inline chat with the card and the last selected line, and leaves the sidebar alone", async () => {
    const { result, onReference, onInline, hide, term } = inlineSetup();
    await act(async () => result.current.ask());
    expect(onInline).toHaveBeenCalledTimes(1);
    expect(onInline.mock.calls[0]?.[0]).toMatchObject({ fromLine: 1, count: 1 });
    expect(onInline.mock.calls[0]?.[1]).toBe(4);
    expect(onReference).not.toHaveBeenCalled();
    expect(hide).toHaveBeenCalled();
    expect(term.clearSelection).toHaveBeenCalled();
  });

  it("Send to chat still goes to the sidebar, without the cursor request", async () => {
    const { result, onReference, onInline } = inlineSetup();
    await act(async () => result.current.send());
    expect(onReference).toHaveBeenCalledTimes(1);
    expect(onReference.mock.calls[0]?.[1]).toBe(false);
    expect(onInline).not.toHaveBeenCalled();
  });

  it("a local terminal's Ask AI opens the inline chat with the text card", async () => {
    const { result, onInline, onReference } = inlineSetup({ localLabel: "Local pwsh", text: "Get-Date" });
    await act(async () => result.current.ask());
    expect(onInline.mock.calls[0]?.[0].quote).toEqual({ label: "Local pwsh", text: "Get-Date" });
    expect(onReference).not.toHaveBeenCalled();
  });
});
