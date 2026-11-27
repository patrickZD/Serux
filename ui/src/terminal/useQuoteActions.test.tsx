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
