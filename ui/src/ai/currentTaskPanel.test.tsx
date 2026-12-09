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

describe("AiPanel: task timeline", () => {
  const toggle = () => screen.getByRole("button", { name: /Task timeline/ });

  it("is folded until the row is opened, and lists the turn's actions", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") });
    });
    expect(screen.queryByRole("list", { name: /Task timeline/ })).toBeNull();
    fireEvent.click(toggle());
    expect(toggle().getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByRole("list", { name: /Task timeline/ }).textContent).toContain("uptime");
  });

  it("scrolls the step row of the item into view on Go to conversation", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") });
    });
    fireEvent.click(toggle());
    fireEvent.click(screen.getByRole("button", { name: "Go to conversation" }));
    expect(scroll).toHaveBeenCalledTimes(1);
    expect((scroll.mock.contexts[0] as HTMLElement).getAttribute("data-item")).toBe("2");
  });

  it("names the target of the action in its row", async () => {
    const { api } = await mount();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: { ...call(2, "running", "uptime"), input: '{"command":"uptime","connection":"Thor A"}' } as Item });
    });
    fireEvent.click(toggle());
    expect(screen.getByRole("list", { name: /Task timeline/ }).querySelector(".srx-ai__tl-target")?.textContent).toBe("Thor A");
  });
});

describe("AiPanel: task timeline, jumps by channel", () => {
  const execCall = (channel?: string): Item => ({
    kind: "tool_call",
    itemId: 2,
    callId: "call-2",
    name: "run_command",
    input: JSON.stringify({ command: "uptime", ...(channel === undefined ? {} : { channel }) }),
    state: "running",
    summary: "",
  });

  async function mountKeyed(opts: {
    jump?: (connection: string, text: string) => boolean;
    viewMirror?: (connection: string, callId: string) => void;
    item: Item;
  }) {
    const api = createFakeAi();
    render(
      <AiPanel
        api={api}
        store={createConversationStore(api)}
        convKey="c1"
        device="thor"
        deviceName={() => "Thor A"}
        connectionName={() => "Thor A"}
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
        onJumpTerminal={opts.jump}
        onViewMirror={opts.viewMirror}
      />,
    );
    await screen.findByRole("textbox");
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "c1");
      api.emit({ type: "item_started", item: { kind: "user", itemId: 1, text: "go", refs: [] } }, "c1");
      api.emit({ type: "item_started", item: opts.item }, "c1");
    });
    fireEvent.click(screen.getByRole("button", { name: /Task timeline/ }));
  }

  it("sends the tab's connection and the command to the window for a terminal action", async () => {
    const jump = vi.fn(() => true);
    await mountKeyed({ jump, viewMirror: vi.fn(), item: execCall("terminal") });
    fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));
    expect(jump).toHaveBeenCalledWith("c1", "uptime");
    expect(screen.queryByRole("button", { name: "View in mirror bar" })).toBeNull();
  });

  it("opens the mirror bar of the tab for an exec action, with no Go to terminal", async () => {
    const viewMirror = vi.fn();
    await mountKeyed({ jump: () => true, viewMirror, item: execCall() });
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "View in mirror bar" }));
    expect(viewMirror).toHaveBeenCalledWith("c1", "call-2");
  });

  it("offers nothing when the window gave no way to jump", async () => {
    await mountKeyed({ item: execCall("terminal") });
    expect(screen.queryByRole("button", { name: "Go to terminal" })).toBeNull();
    expect(screen.queryByRole("button", { name: "View in mirror bar" })).toBeNull();
  });
});
