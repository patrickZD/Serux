import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { AiEvent, Item, Snapshot } from "./api";
import { AsideBox } from "./AsideBox";
import { AsideRefused, type AsideApi } from "./asideApi";
import { emptyChat, type ChatState } from "./chatState";
import { useAside } from "./useAside";

// DESIGN.md 4.9.17 (f), AC-224: the answer is a temporary area. Only the question and what
// followed it show, as plain text; it can be copied and closed, and nothing sends it anywhere.

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

const chatOf = (items: Item[], over: Partial<ChatState> = {}): ChatState => ({
  ...emptyChat(),
  conversation: "c1",
  items,
  ...over,
});

function snapshot(items: Item[], phase: Snapshot["phase"] = "idle"): Snapshot {
  return {
    conversation: "c1",
    seq: 5,
    phase,
    items,
    canRetry: false,
    endpoint: null,
    contextUsed: 0,
    contextLimit: 0,
    queued: [],
    todos: [],
  };
}

beforeEach(async () => {
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("AsideBox", () => {
  const handlers = () => ({ onClose: vi.fn(), onStop: vi.fn(), onAnswerWeb: vi.fn(), onCopy: vi.fn() });

  it("shows only what followed the question, as text, with Copy and Close and no way to send it on", () => {
    const old = [user(1, "earlier"), assistant(2, "earlier answer")];
    const mine = [user(3, "why <b>this</b>?"), assistant(4, "because **so**")];
    const h = handlers();
    render(<AsideBox view={{ question: "why", chat: chatOf([...old, ...mine]), failure: null }} {...h} />);
    expect(screen.queryByText("earlier answer")).toBeNull();
    expect(screen.getByText("why <b>this</b>?")).toBeTruthy();
    expect(document.querySelector("b")).toBeNull();
    expect(screen.getByRole("button", { name: "Copy" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(h.onClose).toHaveBeenCalled();
    const names = screen.getAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(names.join("|")).not.toMatch(/send|run|paste/i);
  });

  // Maintainer 2026-12-16: no title in the box, the look tells it from the chat. The region keeps
  // its name for screen readers.
  it("writes no title and is told from the chat by its look", () => {
    render(<AsideBox view={{ question: "q", chat: chatOf([user(1, "q")]), failure: null }} {...handlers()} />);

    const region = screen.getByRole("region", { name: "Aside" });
    expect(region.textContent ?? "").not.toContain("Aside");
    expect(document.querySelector(".srx-ai__aside-title")).toBeNull();
    expect(region.classList.contains("srx-ai__aside")).toBe(true);
  });

  it("copies the answer text", () => {
    const h = handlers();
    const chat = chatOf([user(1, "q"), assistant(2, "the answer")]);
    render(<AsideBox view={{ question: "q", chat, failure: null }} {...h} />);
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(h.onCopy).toHaveBeenCalledWith("the answer");
  });

  it("offers Stop while it runs and says why a question did not start", () => {
    const h = handlers();
    const running = chatOf([user(1, "q")], { phase: "streaming" });
    const { rerender } = render(<AsideBox view={{ question: "q", chat: running, failure: null }} {...h} />);
    fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    expect(h.onStop).toHaveBeenCalled();
    rerender(<AsideBox view={{ question: "q", chat: null, failure: "no_conversation" }} {...h} />);
    expect(screen.getByText(/nothing to ask about/i)).toBeTruthy();
  });
});

describe("useAside", () => {
  function fake(): AsideApi & { emit: (e: AiEvent) => void } {
    let on: (e: AiEvent) => void = () => undefined;
    return {
      ask: vi.fn(async (_k, _q, _c, onEvent) => {
        on = onEvent;
        // An event that comes before the snapshot waits for it.
        onEvent({ seq: 6, conversation: "c1", type: "item_completed", item: assistant(2, "late") } as AiEvent);
        return snapshot([user(1, "q")], "streaming");
      }),
      stop: vi.fn(async () => undefined),
      answerWeb: vi.fn(async () => undefined),
      close: vi.fn(async () => undefined),
      emit: (e) => on(e),
    };
  }

  it("replays an event that came before the snapshot, then follows the stream", async () => {
    const api = fake();
    const { result } = renderHook(() => useAside("conn-1", api));
    await act(async () => {
      await result.current.ask("q");
    });
    expect(result.current.view?.chat?.items.map((i) => i.itemId)).toEqual([1, 2]);
    act(() => api.emit({ seq: 7, conversation: "c1", type: "turn_stopped", turn: 1 } as AiEvent));
    await waitFor(() => expect(result.current.view?.chat?.seq).toBe(7));
  });

  it("is discarded when the conversation changes, and tells the backend", async () => {
    const api = fake();
    const { result, rerender } = renderHook(({ key }) => useAside(key, api), { initialProps: { key: "a" } });
    await act(async () => {
      await result.current.ask("q");
    });
    rerender({ key: "b" });
    expect(result.current.view).toBeNull();
    expect(api.close).toHaveBeenCalled();
  });

  it("keeps a refusal as a word", async () => {
    const api = fake();
    api.ask = vi.fn(async () => {
      throw new AsideRefused("busy");
    });
    const { result } = renderHook(() => useAside(null, api));
    await act(async () => {
      await result.current.ask("q");
    });
    expect(result.current.view?.failure).toBe("busy");
  });
});
