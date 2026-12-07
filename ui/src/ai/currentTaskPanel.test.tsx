import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { ApprovalEvent } from "./approval";
import type { Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { createFakeAi, type FakeAi } from "./fakeApi";

// DESIGN.md 3.6.4, AC-207: the row above the box follows the action in flight, keeps the level a
// card gave after the card closed, and goes away when the turn ends.

const call = (itemId: number, state: "running" | "done", command: string, result?: string): Item => ({
  kind: "tool_call",
  itemId,
  callId: `call-${itemId}`,
  name: "run_command",
  input: JSON.stringify({ command }),
  state,
  summary: "",
  result,
});

const card = (callId: string, risk: string): ApprovalEvent => ({
  kind: "open",
  key: null,
  actionId: `a-${callId}`,
  nonce: "n",
  callId,
  connection: "c1",
  channel: "exec",
  risk,
  strong: risk === "R2",
  command: "reboot",
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: false,
  chat: null,
});

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount() {
  const api = createFakeAi();
  const stops: Array<(() => boolean) | null> = [];
  render(
    <AiPanel
      api={api}
      device="thor"
      deviceName={() => "Thor A"}
      connectionName={() => "Thor A"}
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
      registerStop={(stop) => stops.push(stop)}
    />,
  );
  await screen.findByRole("textbox");
  return { api, stops };
}

const row = () => screen.queryByRole("region", { name: "Current task" });

async function begin(api: FakeAi) {
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    api.emit({ type: "item_started", item: { kind: "user", itemId: 1, text: "go", refs: [] } });
  });
}

describe("AiPanel: current task row", () => {
  it("is not there when no turn runs", async () => {
    await mount();
    expect(row()).toBeNull();
  });

  it("shows the command that runs and goes away when the turn ends", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") });
    });
    expect(row()?.textContent).toContain("uptime");
    await act(async () => {
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 1 });
    });
    expect(row()).toBeNull();
  });

  it("keeps the level of a card after the card closed", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "reboot") });
      api.emitApproval(card("call-2", "R2"));
    });
    await act(async () => {
      api.emitApproval({ kind: "closed", actionId: "a-call-2", key: null });
    });
    expect(row()?.textContent).toContain("R2");
  });

  it("follows the next action", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "first") });
    });
    await act(async () => {
      api.emit({ type: "item_completed", item: call(2, "done", "first", "状态：succeeded，退出码：0") });
      api.emit({ type: "item_started", item: call(3, "running", "second") });
    });
    expect(row()?.textContent).toContain("second");
    expect(row()?.textContent).not.toContain("first");
  });

  it("stops the turn with the same action as the button under the box", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") });
    });
    const before = api.calls.filter((c) => c.startsWith("stop")).length;
    const stop = screen.getByRole("button", { name: "Stop current task" });
    expect(stop).toBeTruthy();
    await act(async () => {
      fireEvent.click(stop as HTMLElement);
    });
    expect(api.calls.filter((c) => c.startsWith("stop")).length).toBe(before + 1);
  });
});
