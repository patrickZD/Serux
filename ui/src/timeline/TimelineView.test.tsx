import { cleanup, fireEvent, render, screen } from "@testing-library/react";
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
    expect(onJumpConversation).toHaveBeenCalledWith("c1");
  });

  it("jumps to the terminal from an input row", async () => {
    mockRows([inputRow(DAY1)]);
    const onJumpTerminal = vi.fn();
    render(<TimelineView sessionName="s" onJumpTerminal={onJumpTerminal} />);
    fireEvent.click(await screen.findByTitle("Go to terminal"));
    expect(onJumpTerminal).toHaveBeenCalledWith("ssh:thor", "ls");
  });

  it("says so when the conversation of an action cannot be found", async () => {
    mockRows([actionRow(DAY1, "gone")]);
    const onJumpConversation = vi.fn().mockReturnValue(false);
    render(<TimelineView sessionName="s" onJumpConversation={onJumpConversation} />);
    fireEvent.click(await screen.findByTitle("Go to conversation"));
    expect(await screen.findByText("The conversation of this action was not found")).toBeTruthy();
  });
});
