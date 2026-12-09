import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Item } from "../ai/api";
import type { ApprovalEvent } from "../ai/approval";
import { createConversationStore, type ConversationStore } from "../ai/conversationStore";
import { createFakeAi, type FakeAi } from "../ai/fakeApi";
import { initI18n } from "../i18n";
import { MirrorStrip } from "./MirrorStrip";
import type { ExecOutput, MirrorApi } from "./mirrorApi";

// DESIGN.md 3.1.20, AC-212: the strip lists the exec actions of one SSH tab, shows the newest
// lines of a running one as plain text, and sums a finished turn up in one row.
const CONN = "ssh:10-0-0-1";

const call = (itemId: number, state: "running" | "done", command: string, result?: string, channel?: string): Item => ({
  kind: "tool_call",
  itemId,
  callId: `c${itemId}`,
  name: "run_command",
  input: JSON.stringify({ connection: CONN, command, ...(channel === undefined ? {} : { channel }) }),
  state,
  summary: "",
  result,
});

const card = (callId: string, channel = "exec"): ApprovalEvent => ({
  kind: "open",
  key: CONN,
  actionId: `a-${callId}`,
  nonce: "n",
  callId,
  connection: CONN,
  channel,
  risk: "R2",
  strong: true,
  command: "reboot",
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: false,
  chat: null,
});

function output(callId: string, text: string, connectionId = CONN): ExecOutput {
  return { connectionId, actionId: `a-${callId}`, callId, conversationId: "conv", stream: "stdout", text };
}

interface Rig {
  api: FakeAi;
  store: ConversationStore;
  push: (event: ExecOutput) => void;
  stops: number[];
}

function setup(): Rig {
  const api = createFakeAi();
  const store = createConversationStore(api);
  let handler: ((event: ExecOutput) => void) | null = null;
  const mirror: MirrorApi = {
    onOutput: async (h) => {
      handler = h;
      return () => {
        handler = null;
      };
    },
  };
  const stops: number[] = [];
  store.ensure(CONN);
  render(<MirrorStrip connectionId={CONN} store={store} api={mirror} onStop={() => stops.push(1)} />);
  return {
    api,
    store,
    stops,
    push: (event) => {
      handler?.(event);
    },
  };
}

async function begin(api: FakeAi) {
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, CONN);
    api.emit({ type: "item_started", item: { kind: "user", itemId: 1, text: "go", refs: [] } }, CONN);
  });
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => {
    f(0);
    return 1;
  });
  vi.stubGlobal("cancelAnimationFrame", () => undefined);
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const OK = "状态：succeeded，退出码：0\n耗时：64 ms\n[stdout]\nhi";

describe("MirrorStrip", () => {
  it("shows nothing when the tab has no exec action", async () => {
    setup();
    expect(screen.queryByRole("list")).toBeNull();
  });

  it("shows a running exec action with the text that arrives, as plain text", async () => {
    const { api, push } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "tail -f /var/log/x") }, CONN);
    });
    await act(async () => {
      push(output("c2", "<img src=x onerror=alert(1)>\nline two\n"));
    });
    const row = screen.getByText("tail -f /var/log/x").closest("li");
    expect(row?.textContent).toContain("Running");
    const tail = row?.querySelector("pre");
    expect(tail?.textContent).toBe("<img src=x onerror=alert(1)>\nline two");
    expect(row?.querySelector("img")).toBeNull();
  });

  it("keeps only the newest 20 lines", async () => {
    const { api, push } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "seq 100") }, CONN);
    });
    await act(async () => {
      push(output("c2", Array.from({ length: 100 }, (_, i) => `n${i}`).join("\n") + "\n"));
    });
    const lines = screen.getByText("seq 100").closest("li")?.querySelector("pre")?.textContent?.split("\n") ?? [];
    expect(lines).toHaveLength(20);
    expect(lines.at(-1)).toBe("n99");
  });

  it("ignores output of another connection and of a call it does not show", async () => {
    const { api, push } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") }, CONN);
    });
    await act(async () => {
      push(output("c2", "mine\n"));
      push(output("c2", "foreign\n", "ssh:other"));
    });
    expect(screen.getByText("uptime").closest("li")?.querySelector("pre")?.textContent).toBe("mine");
  });

  it("says a waiting command is not sent yet, and drops the sentence once it runs", async () => {
    const { api } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "reboot") }, CONN);
      api.emitApproval(card("c2"));
    });
    expect(screen.getByText(/Waiting for you to approve in the sidebar/)).toBeTruthy();
    await act(async () => {
      api.emitApproval({ kind: "closed", actionId: "a-c2", key: CONN });
    });
    expect(screen.queryByText(/Waiting for you to approve/)).toBeNull();
  });

  it("has no row for a command on the terminal channel", async () => {
    const { api } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "ls", undefined, "terminal") }, CONN);
      api.emitApproval(card("c2", "terminal"));
    });
    expect(screen.queryByText("ls")).toBeNull();
  });

  it("sums a finished turn up in one row that opens", async () => {
    const { api, push } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uname -a") }, CONN);
    });
    await act(async () => {
      push(output("c2", "Linux\n"));
      api.emit({ type: "item_completed", item: call(2, "done", "uname -a", OK) }, CONN);
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 1 }, CONN);
    });
    expect(screen.queryByText("uname -a")).toBeNull();
    const toggle = screen.getByRole("button", { name: "Show this turn" });
    expect(screen.getByText(/1 commands this turn/)).toBeTruthy();
    fireEvent.click(toggle);
    expect(screen.getByText("uname -a")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Hide this turn" })).toBeTruthy();
  });

  it("stops the turn with the same command as the sidebar", async () => {
    const { api, stops } = setup();
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "sleep 60") }, CONN);
    });
    fireEvent.click(screen.getByRole("button", { name: "Stop current task" }));
    expect(stops).toHaveLength(1);
  });
});

describe("MirrorStrip reveal (T168, DESIGN.md 3.6.4)", () => {
  it("opens the folded turn that holds the call and scrolls its row into view", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    const api = createFakeAi();
    const store = createConversationStore(api);
    store.ensure(CONN);
    const mirror: MirrorApi = { onOutput: async () => () => undefined };
    const view = (reveal: { callId: string; nonce: number } | null) => (
      <MirrorStrip connectionId={CONN} store={store} api={mirror} onStop={() => undefined} reveal={reveal} />
    );
    const { rerender } = render(view(null));
    await begin(api);
    await act(async () => {
      api.emit({ type: "item_started", item: call(2, "running", "uptime") }, CONN);
      api.emit({ type: "item_completed", item: call(2, "done", "uptime", OK) }, CONN);
      api.emit({ type: "turn_completed", turn: 1, stopReason: "end_turn", usage: null, elapsedMs: 1 }, CONN);
    });
    expect(screen.queryByText("uptime")).toBeNull();
    rerender(view({ callId: "c2", nonce: 1 }));
    expect(screen.getByText("uptime")).toBeTruthy();
    expect(scroll).toHaveBeenCalled();
    expect((scroll.mock.contexts[0] as HTMLElement).getAttribute("data-call")).toBe("c2");
  });
});
