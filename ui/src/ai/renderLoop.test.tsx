import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { AiEventBody, Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { OpenCard } from "./approval";

// The sidebar must survive a burst of stream events while approval cards come and go: React
// throws "Maximum update depth exceeded" and unmounts the whole panel when any layout effect
// keeps writing state during the burst.

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

const card = (actionId: string): OpenCard => ({
  key: "A",
  actionId,
  nonce: `n-${actionId}`,
  callId: `call-${actionId}`,
  connection: "c1",
  channel: "serial",
  risk: "R2",
  strong: true,
  command: `sudo mkdir -p /var/log/${actionId}`,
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
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("render loop", () => {
  it(
    "keeps the panel up through a burst of deltas and approval cards",
    async () => {
    const errors: unknown[] = [];
    vi.spyOn(console, "error").mockImplementation((...a) => void errors.push(a));
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "go")] }), "A");
    const store = createConversationStore(api);
    render(
      <AiPanel
        api={api}
        store={store}
        convKey="A"
        device="thor"
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => undefined}
        onOpenSettings={() => undefined}
      />,
    );
    await screen.findAllByText("go");
    const body = (b: AiEventBody) => api.emit(b, "A");
    await act(async () => {
      body({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
      body({ type: "item_started", item: assistant(2, "") });
    });
    for (let i = 0; i < 300; i += 1) {
      await act(async () => {
        body({ type: "item_delta", itemId: 2, delta: `word${i} ` });
        if (i % 50 === 10) {
          api.emitApproval({ kind: "open", ...card(`a${i}`) });
        }
        if (i % 50 === 40) {
          api.emitApproval({ kind: "closed", actionId: `a${i - 30}`, key: "A" });
        }
      });
    }
    expect(screen.getByRole("textbox")).toBeTruthy();
    expect(errors.filter((e) => String(e).includes("Maximum update depth"))).toEqual([]);
    },
    15_000,
  );
});
