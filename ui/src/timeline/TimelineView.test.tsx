import { listen } from "@tauri-apps/api/event";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TimelineView } from "./TimelineView";

// Mock the Tauri invoke and listen APIs.
const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => undefined),
}));

beforeAll(async () => { await initI18n({ navigatorLanguages: ["en-US"] }); });
afterEach(cleanup);

describe("TimelineView", () => {
  it("shows a placeholder when there is no session", () => {
    render(<TimelineView sessionName={null} />);
    expect(screen.getByText("No open session.")).toBeTruthy();
  });

  it("renders the search box when a session opens", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: 5, connections: ["com:thor"], indexing: false });
      }
      if (cmd === "timeline_page") {
        return Promise.resolve({ rows: [], matched: 0, total: 5, indexing: false, unreadable: 0 });
      }
      return Promise.resolve();
    });
    render(<TimelineView sessionName="test-session" />);
    expect(screen.getByRole("searchbox")).toBeTruthy();
  });
});

const DAY1 = new Date(2026, 11, 3, 10, 0, 0).getTime();
const DAY2 = new Date(2026, 11, 4, 9, 30, 0).getTime();

const actionRow = (ms: number, conversationId: string | null) => ({
  ms,
  source: "action",
  connection: "ssh:thor",
  text: "uname -a",
  lines: 1,
  detail: "",
  secret: false,
  action: {
    conversationId,
    model: "claude-sonnet-4-20250514",
    risk: "R1",
    verdict: "allow",
    approver: "user",
    ruleId: null,
    exitCode: 0,
    status: "completed",
    durationMs: 1500,
  },
});

const inputRow = (ms: number) => ({
  ms,
  source: "input",
  connection: "ssh:thor",
  text: "ls",
  lines: 1,
  detail: "",
  secret: false,
  action: null,
});

function mockRows(rows: unknown[]) {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === "timeline_open") {
      return Promise.resolve({ total: rows.length, connections: ["ssh:thor"], indexing: false });
    }
    if (cmd === "timeline_page") {
      return Promise.resolve({ rows, matched: rows.length, total: rows.length, indexing: false, unreadable: 0 });
    }
    return Promise.resolve();
  });
}

describe("TimelineView rows (T172, AC-214)", () => {
  it("shows translated exit code and duration, never a raw key", async () => {
    mockRows([actionRow(DAY1, "c1")]);
    render(<TimelineView sessionName="s" />);
    expect(await screen.findByText("exit 0")).toBeTruthy();
    expect(screen.getByText("1.5 s")).toBeTruthy();
    expect(screen.queryByText(/^timeline\./)).toBeNull();
  });

  it("shows model label next to AI source", async () => {
    mockRows([actionRow(DAY1, "c1")]);
    render(<TimelineView sessionName="s" />);
    expect(await screen.findByText("AI action · Sonnet")).toBeTruthy();
  });

  it("groups rows under one header per day", async () => {
    mockRows([inputRow(DAY1), inputRow(DAY2)]);
    render(<TimelineView sessionName="s" />);
    expect(await screen.findByText("2026-12-03")).toBeTruthy();
    expect(screen.getByText("2026-12-04")).toBeTruthy();
  });

  it("jumps to the conversation of an action row", async () => {
    mockRows([actionRow(DAY1, "c1")]);
    const onJumpConversation = vi.fn();
    render(<TimelineView sessionName="s" onJumpConversation={onJumpConversation} />);
    fireEvent.click(await screen.findByTitle("Go to conversation"));
    expect(onJumpConversation).toHaveBeenCalledWith("c1", "ssh:thor");
  });

  it("jumps to the terminal from an input row", async () => {
    mockRows([inputRow(DAY1)]);
    const onJumpTerminal = vi.fn();
    render(<TimelineView sessionName="s" onJumpTerminal={onJumpTerminal} />);
    fireEvent.click(await screen.findByTitle("Go to terminal"));
    expect(onJumpTerminal).toHaveBeenCalledWith("ssh:thor", "ls");
  });

  it("groups rows by day with sticky day headers", async () => {
    const DAY2 = DAY1 + 86_400_000;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: 3, connections: ["ssh:thor"], indexing: false });
      }
      if (cmd === "timeline_page") {
        return Promise.resolve({
          rows: [inputRow(DAY1), inputRow(DAY1 + 1000), inputRow(DAY2)],
          matched: 3, total: 3, indexing: false, unreadable: 0,
        });
      }
      return Promise.resolve();
    });
    render(<TimelineView sessionName="s" />);
    // Both day headers are shown.
    expect(await screen.findByText("2026-12-03")).toBeTruthy();
    expect(screen.getByText("2026-12-04")).toBeTruthy();
    // All three rows render.
    expect(screen.getAllByRole("row")).toHaveLength(3);
  });

  it("fetches again and shows the new row when the backend says rows were appended", async () => {
    // The backend checks the files every <TIMELINE_REFRESH_MS> and emits this event; the window
    // only has to refresh on it (DESIGN.md 3.1.21).
    const handlers: Record<string, (e: { payload: unknown }) => void> = {};
    vi.mocked(listen).mockImplementation(((name: string, cb: (e: { payload: unknown }) => void) => {
      handlers[name] = cb;
      return Promise.resolve(() => undefined);
    }) as unknown as typeof listen);
    let rows = [inputRow(DAY1)];
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: rows.length, connections: ["ssh:thor"], indexing: false });
      }
      if (cmd === "timeline_page") {
        return Promise.resolve({ rows, matched: rows.length, total: rows.length, indexing: false, unreadable: 0 });
      }
      return Promise.resolve();
    });
    render(<TimelineView sessionName="s" />);
    expect(await screen.findByText("Showing 1 of 1")).toBeTruthy();

    rows = [inputRow(DAY1), inputRow(DAY1 + 1000)];
    act(() => handlers["timeline-appended"]!({ payload: { sessionName: "s", total: 2 } }));
    expect(await screen.findByText("Showing 2 of 2")).toBeTruthy();
  });

  it("passes the connection of the row along, and shows the reason an async jump gives", async () => {
    mockRows([actionRow(DAY1, "c1")]);
    // A string is the i18n key of the reason the conversation could not be opened.
    const onJumpConversation = vi.fn().mockResolvedValue("tl.noConversation");
    render(<TimelineView sessionName="s" onJumpConversation={onJumpConversation} />);
    fireEvent.click(await screen.findByTitle("Go to conversation"));
    expect(onJumpConversation).toHaveBeenCalledWith("c1", "ssh:thor");
    expect(await screen.findByText("The conversation of this action was not found")).toBeTruthy();
  });

  it("clears an old reason when the next jump works", async () => {
    mockRows([actionRow(DAY1, "c1")]);
    const onJumpConversation = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    render(<TimelineView sessionName="s" onJumpConversation={onJumpConversation} />);
    const button = await screen.findByTitle("Go to conversation");
    fireEvent.click(button);
    expect(await screen.findByText("The conversation of this action was not found")).toBeTruthy();
    fireEvent.click(button);
    await vi.waitFor(() => expect(screen.queryByText("The conversation of this action was not found")).toBeNull());
  });

  it("says so when the conversation of an action cannot be found", async () => {
    mockRows([actionRow(DAY1, "gone")]);
    const onJumpConversation = vi.fn().mockReturnValue(false);
    render(<TimelineView sessionName="s" onJumpConversation={onJumpConversation} />);
    fireEvent.click(await screen.findByTitle("Go to conversation"));
    expect(await screen.findByText("The conversation of this action was not found")).toBeTruthy();
  });
});

// DESIGN.md 3.1.21: the timeline is a panel opened on demand and shows one conversation.
describe("TimelineView as a panel of one conversation", () => {
  const lastPageRequest = () => {
    const calls = invokeMock.mock.calls.filter((c) => c[0] === "timeline_page");
    return (calls[calls.length - 1]?.[1] as { request: Record<string, unknown> }).request;
  };

  it("asks for its connection and its conversation, and has no connection chips", async () => {
    mockRows([inputRow(DAY1)]);
    render(<TimelineView sessionName="s" connection="ssh:thor" conversation="c1" title="N1100 · ping" />);
    await screen.findByText("ls");
    expect(lastPageRequest()).toMatchObject({ connections: ["ssh:thor"], conversation: "c1" });
    expect(screen.queryByText("ssh:thor", { selector: ".srx-tl__chip" })).toBeNull();
  });

  it("names the conversation it shows in a title", async () => {
    mockRows([inputRow(DAY1)]);
    render(<TimelineView sessionName="s" connection="ssh:thor" conversation="c1" title="N1100 · ping" />);
    expect(await screen.findByRole("heading", { name: "N1100 · ping" })).toBeTruthy();
  });

  it("fetches again for the other conversation when the shown chat changes", async () => {
    mockRows([inputRow(DAY1)]);
    const { rerender } = render(
      <TimelineView sessionName="s" connection="ssh:thor" conversation="c1" title="A" />,
    );
    await screen.findByText("ls");
    rerender(<TimelineView sessionName="s" connection="ssh:thor" conversation="c2" title="B" />);
    await screen.findByRole("heading", { name: "B" });
    await vi.waitFor(() => expect(lastPageRequest()).toMatchObject({ conversation: "c2" }));
  });

  it("closes with the close button and with Esc", async () => {
    mockRows([inputRow(DAY1)]);
    const onClose = vi.fn();
    render(<TimelineView sessionName="s" connection="ssh:thor" title="A" onClose={onClose} />);
    await screen.findByText("ls");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(screen.getByRole("region", { name: "A" }), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});

// DESIGN.md 3.1.21 (2026-12-09(c)): windowed list, stable expand key, labelled hover buttons.
describe("TimelineView windowing (AC-215)", () => {
  const BIG = 50_000;
  const bigRow = (i: number) => ({ ...inputRow(DAY1 + i * 1000), text: `cmd-${i}` });

  function mockBig() {
    invokeMock.mockImplementation((cmd: string, args?: { request?: { offset: number; limit: number } }) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: BIG, connections: ["ssh:thor"], indexing: false });
      }
      if (cmd === "timeline_page") {
        const { offset, limit } = args!.request!;
        const rows = Array.from({ length: Math.max(0, Math.min(limit, BIG - offset)) }, (_, k) => bigRow(offset + k));
        return Promise.resolve({ rows, matched: BIG, total: BIG, indexing: false, unreadable: 0 });
      }
      return Promise.resolve();
    });
  }
  const pageCalls = () =>
    invokeMock.mock.calls.filter((c) => c[0] === "timeline_page").map((c) => (c[1] as { request: { offset: number; limit: number } }).request);

  it("draws only a window of 50000 rows and takes the total from the backend", async () => {
    mockBig();
    render(<TimelineView sessionName="s" />);
    expect(await screen.findByText("cmd-0")).toBeTruthy();
    expect(screen.getAllByRole("row").length).toBeLessThan(120);
    expect(screen.getByText(/of 50000$/)).toBeTruthy();
    expect(pageCalls().every((r) => r.limit <= 500)).toBe(true);
  });

  it("fetches the page under the scroll position and drops the far rows from the DOM", async () => {
    mockBig();
    const { container } = render(<TimelineView sessionName="s" />);
    await screen.findByText("cmd-0");
    const list = container.querySelector(".srx-tl__list") as HTMLElement;
    list.scrollTop = 25_000 * 28;
    fireEvent.scroll(list);
    expect(await screen.findByText("cmd-25000")).toBeTruthy();
    expect(pageCalls().some((r) => r.offset <= 25_000 && r.offset + r.limit > 25_000)).toBe(true);
    expect(screen.queryByText("cmd-0")).toBeNull();
    expect(screen.getAllByRole("row").length).toBeLessThan(120);
  });
});

describe("TimelineView rows: key, labels, line count", () => {
  const outRow = (ms: number, text: string) => ({
    ...inputRow(ms), source: "output", text, lines: 4, detail: "a\nb\nc\nd",
  });

  it("writes the line count once on a collapsed output row", async () => {
    mockRows([outRow(DAY1, "boot")]);
    render(<TimelineView sessionName="s" />);
    await screen.findByText("boot");
    expect(screen.getAllByText(/4 lines/)).toHaveLength(1);
  });

  it("keeps a row expanded by its key when a filter reorders the rows", async () => {
    const a = outRow(DAY1, "row-a");
    const b = outRow(DAY1 + 5000, "row-b");
    invokeMock.mockImplementation((cmd: string, args?: { request?: { query?: string } }) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: 2, connections: ["ssh:thor"], indexing: false });
      }
      const rows = args?.request?.query === "x" ? [b, a] : [a, b];
      return Promise.resolve({ rows, matched: 2, total: 2, indexing: false, unreadable: 0 });
    });
    render(<TimelineView sessionName="s" />);
    await screen.findByText("row-a");
    fireEvent.click(screen.getAllByText(/4 lines/)[0]!);
    expect(screen.getAllByText("Collapse")).toHaveLength(1);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "x" } });
    await vi.waitFor(() => expect(screen.getAllByRole("row")[0]!.textContent).toContain("row-b"));
    const rows = screen.getAllByRole("row");
    expect(rows[0]!.textContent).not.toContain("Collapse");
    expect(rows[1]!.textContent).toContain("Collapse");
  });

  it("labels the hover buttons with text, not only an icon", async () => {
    mockRows([inputRow(DAY1)]);
    render(<TimelineView sessionName="s" onJumpTerminal={() => undefined} />);
    const button = await screen.findByTitle("Go to terminal");
    expect(button.textContent).toContain("Go to terminal");
  });
});
