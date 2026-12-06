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
    expect(await screen.findByText("AI action Sonnet")).toBeTruthy();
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

  it("asks for the row before the page when scrolled, and puts no day marker on a row of the same day", async () => {
    const calls: { offset: number; limit: number }[] = [];
    invokeMock.mockImplementation((cmd: string, args: { request?: { offset: number; limit: number } }) => {
      if (cmd === "timeline_open") {
        return Promise.resolve({ total: 50, connections: ["ssh:thor"], indexing: false });
      }
      if (cmd === "timeline_page") {
        const req = args.request!;
        calls.push({ offset: req.offset, limit: req.limit });
        // Row 9 (the lead) and row 10 are on the same day.
        const rows = req.offset === 0 ? [inputRow(DAY1)] : [inputRow(DAY1), inputRow(DAY1 + 1000)];
        return Promise.resolve({ rows, matched: 50, total: 50, indexing: false, unreadable: 0 });
      }
      return Promise.resolve();
    });
    const { container } = render(<TimelineView sessionName="s" />);
    await screen.findByText("2026-12-03");
    const list = container.querySelector(".srx-tl__list") as HTMLElement;
    list.scrollTop = 32 * 10;
    fireEvent.scroll(list);
    await screen.findAllByRole("row");
    await vi.waitFor(() => expect(calls.some((c) => c.offset === 9)).toBe(true));
    expect(screen.queryByText("2026-12-03")).toBeNull();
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
