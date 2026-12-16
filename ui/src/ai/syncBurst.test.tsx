import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";

// The Tauri channel delivers queued frames in one task, so a burst reaches the store with no
// await in between. React renders synchronously on each store change there; if a render writes
// the store again the nested-update limit trips ("Maximum update depth exceeded").

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("synchronous burst", () => {
  it("takes many deltas in one task without a nested-update error", async () => {
    const errors: string[] = [];
    vi.spyOn(console, "error").mockImplementation((...a) => void errors.push(a.map(String).join(" ")));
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

    // No await between emissions: this is one task, as the channel delivers them.
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "A");
    api.emit({ type: "item_started", item: assistant(2, "") }, "A");
    for (let i = 0; i < 400; i += 1) {
      api.emit({ type: "item_delta", itemId: 2, delta: `w${i} ` }, "A");
    }
    await act(async () => {});

    expect(errors.filter((e) => e.includes("Maximum update depth"))).toEqual([]);
    expect(screen.getByRole("textbox")).toBeTruthy();
  });
});
