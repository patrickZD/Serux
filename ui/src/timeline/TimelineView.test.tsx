import { cleanup, render, screen } from "@testing-library/react";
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
