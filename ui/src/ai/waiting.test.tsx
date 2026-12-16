import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { WAITING_AFTER_MS } from "./waiting";

// A turn that is "answering" with nothing coming back looked like a hang. After a few quiet
// seconds the status says it is waiting for the model; a word arriving takes that back.

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

beforeEach(async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

async function open() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "hello")] }), "A");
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
  await screen.findAllByText("hello");
  return api;
}

describe("waiting for the model", () => {
  it("says so after a quiet stretch, and not before", async () => {
    const api = await open();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "A");
    });

    expect(screen.getByText("Answering")).toBeTruthy();
    expect(screen.queryByText("Waiting for the model")).toBeNull();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(WAITING_AFTER_MS + 100);
    });

    expect(screen.getByText("Waiting for the model")).toBeTruthy();
    expect(screen.queryByText("Answering")).toBeNull();
  });

  it("goes back to answering as soon as text arrives", async () => {
    const api = await open();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "A");
      await vi.advanceTimersByTimeAsync(WAITING_AFTER_MS + 100);
    });
    expect(screen.getByText("Waiting for the model")).toBeTruthy();

    await act(async () => {
      api.emit({ type: "item_started", item: assistant(2, "") }, "A");
      api.emit({ type: "item_delta", itemId: 2, delta: "Hi" }, "A");
    });

    expect(screen.getByText("Answering")).toBeTruthy();
    expect(screen.queryByText("Waiting for the model")).toBeNull();
  });
});
