import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import type { Item } from "../ai/api";
import { createConversationStore } from "../ai/conversationStore";
import { createFakeAi, type FakeAi } from "../ai/fakeApi";
import { initI18n } from "../i18n";
import { BOTTOM_HEIGHT_KEY, BottomPanel } from "./BottomPanel";
import { idleMirrorApi } from "./mirrorApi";

// DESIGN.md 3.1.20: a collapsible panel under an SSH terminal, its height kept in localStorage.
const CONN = "ssh:10-0-0-1";

const run = (state: "running" | "done", itemId = 2): Item => ({
  kind: "tool_call",
  itemId,
  callId: `c${itemId}`,
  name: "run_command",
  input: JSON.stringify({ connection: CONN, command: "uptime" }),
  state,
  summary: "",
  result: state === "done" ? "状态：succeeded，退出码：0\n耗时：5 ms\n[stdout]\nup" : undefined,
});

function mount(reveal: { callId: string; nonce: number } | null = null): FakeAi {
  const api = createFakeAi();
  const store = createConversationStore(api);
  store.ensure(CONN);
  render(<BottomPanel connectionId={CONN} store={store} api={idleMirrorApi} onStop={() => undefined} reveal={reveal} />);
  return api;
}

async function begin(api: FakeAi) {
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, CONN);
    api.emit({ type: "item_started", item: { kind: "user", itemId: 1, text: "go", refs: [] } }, CONN);
    api.emit({ type: "item_started", item: run("running") }, CONN);
  });
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("BottomPanel", () => {
  it("starts folded and shows only its title", () => {
    mount();
    expect(screen.getByRole("button", { name: "Expand the bottom panel" })).toBeTruthy();
    expect(screen.queryByRole("separator")).toBeNull();
  });

  it("opens by itself when a command runs, and the person can fold it again", async () => {
    const api = mount();
    await begin(api);
    expect(screen.getByText("uptime")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Collapse the bottom panel" }));
    expect(screen.getByRole("button", { name: "Expand the bottom panel" })).toBeTruthy();
    // The same command going on does not open it again.
    await act(async () => {
      api.emit({ type: "item_started", item: run("running", 3) }, CONN);
    });
    expect(screen.getByRole("button", { name: "Expand the bottom panel" })).toBeTruthy();
  });

  it("keeps the rows while folded", async () => {
    const api = mount();
    await begin(api);
    fireEvent.click(screen.getByRole("button", { name: "Collapse the bottom panel" }));
    fireEvent.click(screen.getByRole("button", { name: "Expand the bottom panel" }));
    expect(screen.getByText("uptime")).toBeTruthy();
  });

  it("keeps the height the person sets, and reads it back", () => {
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Expand the bottom panel" }));
    const bar = screen.getByRole("separator");
    fireEvent.keyDown(bar, { key: "ArrowUp", shiftKey: true });
    const stored = localStorage.getItem(BOTTOM_HEIGHT_KEY);
    expect(stored).not.toBeNull();
    cleanup();
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Expand the bottom panel" }));
    expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe(stored);
  });

  it("falls back to the default height when the stored one is not a number", () => {
    localStorage.setItem(BOTTOM_HEIGHT_KEY, "tall");
    mount();
    fireEvent.click(screen.getByRole("button", { name: "Expand the bottom panel" }));
    expect(Number(screen.getByRole("separator").getAttribute("aria-valuenow"))).toBeGreaterThan(0);
  });

  it("opens when asked to show a call, with nothing running (T168)", () => {
    mount({ callId: "c2", nonce: 1 });
    expect(screen.getByRole("button", { name: "Collapse the bottom panel" })).toBeTruthy();
  });

  it("stays folded without a reveal request", () => {
    mount(null);
    expect(screen.getByRole("button", { name: "Expand the bottom panel" })).toBeTruthy();
  });
});
