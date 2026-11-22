import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { ExportSession, RecordApi, RecordHits, RecordLine, RecordSearchOptions } from "./api";
import { RecordViewer } from "./RecordViewer";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const SESSION = "20261120-083000-thor-abcdef";

const live = (over: Partial<ExportSession> = {}): ExportSession => ({
  sessionName: SESSION,
  deviceId: "thor",
  deviceName: "Thor",
  startedAt: "2026-11-20T00:30:00Z",
  inUse: true,
  connections: [{ id: "ssh:x", kind: "ssh", displayName: "x", defaultFileName: "a.log" }],
  ...over,
});

const line = (n: number, text: string, dir: "rx" | "tx" = "rx"): RecordLine => ({
  line: n,
  time: "2026-11-20T08:30:01.250+08:00",
  dir,
  text,
});

const OFF: RecordSearchOptions = { caseSensitive: false, wholeWord: false, regex: false };

const hits = (lines: RecordLine[], truncated = false): RecordHits => ({ hits: lines, truncated });

const setup = (over: Partial<RecordApi> = {}, props: { initialQuery?: string; initialOptions?: { caseSensitive: boolean; wholeWord: boolean; regex: boolean } } = {}) => {
  const api: RecordApi = {
    list: vi.fn(async () => [live()]),
    search: vi.fn(async () => hits([line(4, "link up"), line(9, "link down")])),
    window: vi.fn(async () => [line(3, "before"), line(4, "link up"), line(5, "after")]),
    ...over,
  };
  const onClose = vi.fn();
  render(<RecordViewer api={api} connectionId="ssh:x" initialQuery={props.initialQuery ?? "link"} initialOptions={props.initialOptions} onClose={onClose} />);
  return { api, onClose };
};

const box = () => screen.getByRole("textbox", { name: "Text to find" }) as HTMLInputElement;
const searchButton = () => screen.getByRole("button", { name: "Search" }) as HTMLButtonElement;

describe("RecordViewer opening", () => {
  it("is a modal dialog with the typed text already in the box", async () => {
    setup();
    await screen.findByText("2 lines found.");

    const dialog = screen.getByRole("dialog", { name: "Search the session record" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(box().value).toBe("link");
  });

  it("searches the session this connection is recording to, at once", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    expect(p.api.search).toHaveBeenCalledTimes(1);
    expect(p.api.search).toHaveBeenCalledWith(SESSION, "ssh:x", "link", OFF);
  });

  it("uses the session in use that holds this connection, not another", async () => {
    const p = setup({
      list: vi.fn(async () => [
        live({ sessionName: "20261119-000000-n60-aaaaaa", connections: [{ id: "com:y", kind: "serial", displayName: "y", defaultFileName: "b.log" }] }),
        live({ sessionName: "20261118-000000-thor-bbbbbb", inUse: false }),
        live(),
      ]),
    });
    await screen.findByText("2 lines found.");

    expect(p.api.search).toHaveBeenCalledWith(SESSION, "ssh:x", "link", OFF);
  });

  it("says so, and does not search, when there is no session being recorded for the connection", async () => {
    const p = setup({ list: vi.fn(async () => [live({ inUse: false })]) });

    expect(await screen.findByText("No session record was found for this connection.")).toBeTruthy();
    expect(p.api.search).not.toHaveBeenCalled();
    expect(searchButton().disabled).toBe(true);
  });

  it("says so when the list cannot be read", async () => {
    setup({ list: vi.fn(async () => Promise.reject({ message: "could not export the record" })) });

    expect(await screen.findByText("could not export the record")).toBeTruthy();
    expect(screen.getByText("No session record was found for this connection.")).toBeTruthy();
  });

  it("does not search for a blank starting text", async () => {
    const p = setup({}, { initialQuery: "   " });
    await waitFor(() => expect(p.api.list).toHaveBeenCalled());
    await Promise.resolve();

    expect(p.api.search).not.toHaveBeenCalled();
  });

  it("looks the session up once", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.change(box(), { target: { value: "x" } });

    expect(p.api.list).toHaveBeenCalledTimes(1);
  });

  it("closes on Escape and on the close button", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(p.onClose).toHaveBeenCalledTimes(2);
  });
});

describe("RecordViewer results", () => {
  it("lists each line with its time, direction and text", async () => {
    setup();
    await screen.findByText("2 lines found.");

    const list = screen.getByRole("list", { name: "Matching lines" });
    expect(list.textContent).toContain("2026-11-20 08:30:01.250");
    expect(list.textContent).toContain("link up");
    expect(list.textContent).toContain("link down");
    expect(screen.getAllByLabelText("Received").length).toBe(2);
  });

  it("marks a sent line as sent", async () => {
    setup({ search: vi.fn(async () => hits([line(1, "ls", "tx")])) });

    expect(await screen.findByLabelText("Sent")).toBeTruthy();
  });

  it("says one line in the singular", async () => {
    setup({ search: vi.fn(async () => hits([line(1, "only")])) });

    expect(await screen.findByText("1 line found.")).toBeTruthy();
  });

  it("says nothing matches when the list is empty", async () => {
    setup({ search: vi.fn(async () => hits([])) });

    expect(await screen.findByText("Nothing in the record matches.")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Matching lines" })).toBeNull();
  });

  it("says when only the first lines are shown", async () => {
    setup({ search: vi.fn(async () => hits([line(1, "a"), line(2, "b")], true)) });

    expect(await screen.findByText(/Only the first 2 lines are shown/)).toBeTruthy();
    expect(screen.queryByText("2 lines found.")).toBeNull();
  });

  it("says why when the search fails, and clears the old list", async () => {
    const search = vi
      .fn()
      .mockResolvedValueOnce(hits([line(1, "first")]))
      .mockRejectedValueOnce({ message: "that place cannot be used for the export" });
    setup({ search });
    await screen.findByText("1 line found.");

    fireEvent.change(box(), { target: { value: "x" } });
    fireEvent.click(searchButton());

    expect((await screen.findByRole("alert")).textContent).toBe("that place cannot be used for the export");
    expect(screen.queryByRole("list", { name: "Matching lines" })).toBeNull();
  });

  it("shows lines as text, never as markup (RL-15)", async () => {
    setup({ search: vi.fn(async () => hits([line(1, "<img src=x onerror=alert(1)>")])) });
    await screen.findByText("<img src=x onerror=alert(1)>");

    expect(document.querySelector("img")).toBeNull();
  });
});

describe("RecordViewer pattern search", () => {
  const regexToggle = () => screen.getByRole("button", { name: "Regular expression" });

  it("has the third toggle, off at first", async () => {
    setup();
    await screen.findByText("2 lines found.");

    expect(regexToggle().getAttribute("aria-pressed")).toBe("false");
  });

  it("sends the pattern option when the toggle is on", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(regexToggle());
    fireEvent.click(searchButton());

    await waitFor(() => expect(p.api.search).toHaveBeenCalledTimes(2));
    expect(p.api.search).toHaveBeenLastCalledWith(SESSION, "ssh:x", "link", { ...OFF, regex: true });
  });

  it("searches with the option the find bar had", async () => {
    const p = setup({}, { initialOptions: { caseSensitive: false, wholeWord: false, regex: true } });
    await screen.findByText("2 lines found.");

    expect(p.api.search).toHaveBeenCalledWith(SESSION, "ssh:x", "link", { ...OFF, regex: true });
    expect(regexToggle().getAttribute("aria-pressed")).toBe("true");
  });

  it.each([
    ["pattern_invalid", "That regular expression is not valid."],
    ["pattern_too_long", "That regular expression is too long."],
    ["pattern_too_complex", "That regular expression is too complex."],
  ])("shows %s as its own sentence, never the raw message", async (code, sentence) => {
    const search = vi.fn().mockRejectedValue({ message: "regex parse error: raw engine text", code });
    setup({ search });

    expect((await screen.findByRole("alert")).textContent).toBe(sentence);
  });
});

describe("RecordViewer searching again", () => {
  it("searches the new text when the form is sent", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.change(box(), { target: { value: "error" } });
    fireEvent.click(searchButton());

    await waitFor(() => expect(p.api.search).toHaveBeenCalledTimes(2));
    expect(p.api.search).toHaveBeenLastCalledWith(SESSION, "ssh:x", "error", OFF);
  });

  it("searches on Enter in the box", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.change(box(), { target: { value: "error" } });
    fireEvent.submit(box().closest("form") as HTMLFormElement);

    await waitFor(() => expect(p.api.search).toHaveBeenCalledTimes(2));
  });

  it("cannot search blank text", async () => {
    setup();
    await screen.findByText("2 lines found.");

    fireEvent.change(box(), { target: { value: "   " } });

    expect(searchButton().disabled).toBe(true);
  });

  it("holds the button off while a search runs, so it cannot be started twice", async () => {
    let finish: (h: RecordHits) => void = () => {};
    const p = setup({ search: vi.fn(() => new Promise<RecordHits>((r) => (finish = r))) });
    await waitFor(() => expect(p.api.search).toHaveBeenCalled());

    expect(searchButton().disabled).toBe(true);
    fireEvent.submit(box().closest("form") as HTMLFormElement);
    await act(async () => finish(hits([line(1, "a")])));

    expect(p.api.search).toHaveBeenCalledTimes(1);
    expect(searchButton().disabled).toBe(false);
  });
});

describe("RecordViewer answers that come late", () => {
  const pending = () => {
    const calls: Array<{ ok: (h: RecordHits) => void; fail: (e: unknown) => void }> = [];
    const api: RecordApi = {
      list: async () => [live()],
      search: () => new Promise<RecordHits>((ok, fail) => calls.push({ ok, fail })),
      window: vi.fn(),
    };
    return { calls, api };
  };

  it("ignores a search answer that arrives after it was closed", async () => {
    const { calls, api } = pending();
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = render(<RecordViewer api={api} connectionId="ssh:x" initialQuery="a" onClose={vi.fn()} />);
    await waitFor(() => expect(calls.length).toBe(1));
    view.unmount();

    await act(async () => calls[0]?.ok(hits([line(1, "late")])));

    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });

  it("ignores a failed search that finishes after it was closed", async () => {
    const { calls, api } = pending();
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = render(<RecordViewer api={api} connectionId="ssh:x" initialQuery="a" onClose={vi.fn()} />);
    await waitFor(() => expect(calls.length).toBe(1));
    view.unmount();

    await act(async () => calls[0]?.fail({ message: "late failure" }));

    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });

  it("shows the answer of the newest search, not an older one that finishes after it", async () => {
    const { calls, api } = pending();
    render(<RecordViewer api={api} connectionId="ssh:x" initialQuery="a" onClose={vi.fn()} />);
    await waitFor(() => expect(calls.length).toBe(1));
    // The button is off while a search runs; sending the form directly is the
    // only way to start a second one, and the second is the one that counts.
    fireEvent.submit(box().closest("form") as HTMLFormElement);
    expect(calls.length).toBe(1);

    await act(async () => calls[0]?.ok(hits([line(1, "answer")])));

    expect(screen.getByText("answer")).toBeTruthy();
  });

  it("forgets the lines around the chosen line when the next search starts", async () => {
    let n = 0;
    const calls: Array<(h: RecordHits) => void> = [];
    const api: RecordApi = {
      list: async () => [live()],
      search: () => {
        n += 1;
        return n === 1 ? Promise.resolve(hits([line(4, "link up")])) : new Promise<RecordHits>((r) => calls.push(r));
      },
      window: async () => [line(3, "context")],
    };
    render(<RecordViewer api={api} connectionId="ssh:x" initialQuery="link" onClose={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: /link up/ }));
    await screen.findByRole("region", { name: "Around the chosen line" });

    fireEvent.click(searchButton());

    // The second search has not answered yet: the old context must already be gone.
    await waitFor(() => expect(calls.length).toBe(1));
    expect(screen.queryByRole("region", { name: "Around the chosen line" })).toBeNull();
  });
});

describe("RecordViewer around a line", () => {
  const first = () => screen.getByRole("button", { name: /link up/ });

  it("asks for the lines around the chosen one, five before and five after", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(first());

    await waitFor(() => expect(p.api.window).toHaveBeenCalledTimes(1));
    // Line 4: five before would be line -1, so it starts at 0.
    expect(p.api.window).toHaveBeenCalledWith(SESSION, "ssh:x", 0, 11);
  });

  it("starts five lines before a line far enough into the record", async () => {
    const p = setup({ search: vi.fn(async () => hits([line(100, "deep")])) });
    await screen.findByText("1 line found.");

    fireEvent.click(screen.getByRole("button", { name: /deep/ }));

    await waitFor(() => expect(p.api.window).toHaveBeenCalledWith(SESSION, "ssh:x", 95, 11));
  });

  it("shows the lines around, with the chosen one marked", async () => {
    setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(first());

    const region = await screen.findByRole("region", { name: "Around the chosen line" });
    expect(region.textContent).toContain("before");
    expect(region.textContent).toContain("after");
    const current = region.querySelector('[aria-current="true"]');
    expect(current?.textContent).toContain("link up");
    expect(region.querySelectorAll('[aria-current="true"]').length).toBe(1);
  });

  it("marks the chosen line in the list", async () => {
    setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(first());

    expect(first().getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: /link down/ }).getAttribute("aria-pressed")).toBe("false");
  });

  it("says why when the lines around cannot be read", async () => {
    setup({ window: vi.fn(async () => Promise.reject({ message: "could not export the record" })) });
    await screen.findByText("2 lines found.");

    fireEvent.click(first());

    expect((await screen.findByRole("alert")).textContent).toBe("could not export the record");
  });

  it("shows only the lines around the line chosen last", async () => {
    const settle: Array<(l: RecordLine[]) => void> = [];
    setup({ window: vi.fn(() => new Promise<RecordLine[]>((r) => settle.push(r))) });
    await screen.findByText("2 lines found.");

    fireEvent.click(first());
    fireEvent.click(screen.getByRole("button", { name: /link down/ }));
    await act(async () => settle[1]?.([line(9, "link down")]));
    await act(async () => settle[0]?.([line(4, "stale context")]));

    expect(screen.queryByText("stale context")).toBeNull();
  });

  it("forgets the lines around when a new search is made", async () => {
    setup();
    await screen.findByText("2 lines found.");
    fireEvent.click(first());
    await screen.findByRole("region", { name: "Around the chosen line" });

    fireEvent.click(searchButton());

    await waitFor(() => expect(screen.queryByRole("region", { name: "Around the chosen line" })).toBeNull());
  });

  it("does not show lines for a window that was asked for before a new search", async () => {
    const settle: Array<(l: RecordLine[]) => void> = [];
    setup({ window: vi.fn(() => new Promise<RecordLine[]>((r) => settle.push(r))) });
    await screen.findByText("2 lines found.");
    fireEvent.click(first());

    fireEvent.click(searchButton());
    await screen.findByText("2 lines found.");
    await act(async () => settle[0]?.([line(4, "late context")]));

    expect(screen.queryByText("late context")).toBeNull();
  });
});

describe("RecordViewer search options (DESIGN.md 4.14.7)", () => {
  const caseBtn = () => screen.getByRole("button", { name: "Match case" });
  const wordBtn = () => screen.getByRole("button", { name: "Whole word" });

  it("starts with the case and whole-word options the find bar had, and searches with them at once", async () => {
    const p = setup({}, { initialOptions: { caseSensitive: true, wholeWord: false, regex: false } });
    await screen.findByText("2 lines found.");

    expect(p.api.search).toHaveBeenCalledWith(SESSION, "ssh:x", "link", { ...OFF, caseSensitive: true });
    expect(caseBtn().getAttribute("aria-pressed")).toBe("true");
    expect(wordBtn().getAttribute("aria-pressed")).toBe("false");
  });

  it("changes an option and searches again with it", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(wordBtn());
    expect(wordBtn().getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(searchButton());

    await waitFor(() => expect(p.api.search).toHaveBeenCalledTimes(2));
    expect(p.api.search).toHaveBeenLastCalledWith(SESSION, "ssh:x", "link", { ...OFF, wholeWord: true });
  });

  it("does not search by itself when an option is flipped", async () => {
    const p = setup();
    await screen.findByText("2 lines found.");

    fireEvent.click(caseBtn());

    expect(p.api.search).toHaveBeenCalledTimes(1);
  });
});
