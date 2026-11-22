import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item, TurnError } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string, interrupted = false): Item => ({
  kind: "assistant",
  itemId,
  text,
  interrupted,
});
const reasoning = (itemId: number, summary: string): Item => ({
  kind: "reasoning",
  itemId,
  summary,
  interrupted: false,
});
const tool = (itemId: number, name: string, state: "generating" | "running" | "done" | "failed"): Item => ({
  kind: "tool_call",
  itemId,
  callId: `call-${itemId}`,
  name,
  input: "{}",
  state,
  summary: "",
});

function chat(items: Item[], over: Partial<ChatState> = {}): ChatState {
  return { ...emptyChat(), conversation: "c1", items, ...over };
}

function show(state: ChatState, onRetry = vi.fn()) {
  const view = render(<MessageList chat={state} onRetry={onRetry} />);
  return { view, onRetry, again: (next: ChatState) => view.rerender(<MessageList chat={next} onRetry={onRetry} />) };
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("MessageList items", () => {
  it("shows the user message as plain text and the assistant message as Markdown", () => {
    show(chat([user(1, "**not bold** <b>x</b>"), assistant(2, "a **bold** word")]));
    expect(screen.getByText("**not bold** <b>x</b>")).toBeTruthy();
    expect(document.querySelector("b")).toBeNull();
    expect(document.querySelector(".srx-ai__msg--assistant strong")?.textContent).toBe("bold");
  });

  it("shows the empty hint when there are no items", () => {
    show(chat([]));
    expect(screen.getByText("Ask a question about this device.")).toBeTruthy();
  });

  it("puts a caret only on the growing item", () => {
    show(chat([assistant(1, "done"), assistant(2, "par")], { growing: 2, phase: "streaming" }));
    const carets = document.querySelectorAll(".srx-ai__caret");
    expect(carets).toHaveLength(1);
    expect(carets[0]?.closest(".srx-ai__msg")?.textContent).toContain("par");
  });

  it("marks an interrupted answer and keeps its text", () => {
    show(chat([assistant(1, "half", true)]));
    expect(screen.getByText("half")).toBeTruthy();
    expect(screen.getByText("Interrupted")).toBeTruthy();
  });

  it("draws a neutral card for a tool call with its name and a state label", () => {
    show(chat([tool(1, "read_terminal", "generating"), tool(2, "host_probe", "done")]));
    const cards = document.querySelectorAll(".srx-ai__tool");
    expect(cards).toHaveLength(2);
    expect(within(cards[0] as HTMLElement).getByText("read_terminal")).toBeTruthy();
    expect(within(cards[0] as HTMLElement).getByText("Generating")).toBeTruthy();
    expect(within(cards[1] as HTMLElement).getByText("Done")).toBeTruthy();
  });

  it("shows the notice lines", () => {
    show(chat([{ kind: "notice", itemId: 9, notice: "compacted", text: "" }]));
    expect(screen.getByText("Earlier content was condensed")).toBeTruthy();
  });

  it("puts the turn count and the line number into the resume notices", () => {
    show(
      chat([
        { kind: "notice", itemId: 1, notice: "resume_truncated", text: "3" },
        { kind: "notice", itemId: 2, notice: "resume_partial", text: "42" },
      ]),
    );
    expect(screen.getByText("Earlier 3 turns are not in the context")).toBeTruthy();
    expect(screen.getByText(/From line 42 the record could not be read/)).toBeTruthy();
  });
});

describe("thinking block", () => {
  it("is collapsed by default with a one-line summary and a toggle", () => {
    show(chat([reasoning(1, "First idea\nsecond line of thought")]));
    const toggle = screen.getByRole("button", { name: /Thinking|Thought/ });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.getByText("First idea")).toBeTruthy();
    expect(screen.queryByText(/second line of thought/)).toBeNull();
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(document.querySelector(".srx-ai__think-body")?.textContent).toBe("First idea\nsecond line of thought");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
  });

  it("says Thinking while it grows and Thought when it is complete", () => {
    const { again } = show(chat([reasoning(1, "hm")], { growing: 1, phase: "streaming" }));
    expect(screen.getByRole("button", { name: /^Thinking/ })).toBeTruthy();
    again(chat([reasoning(1, "hm")], { growing: null }));
    expect(screen.getByRole("button", { name: /^Thought/ })).toBeTruthy();
  });

  it("counts the seconds it was growing", () => {
    vi.useFakeTimers();
    try {
      const { again } = show(chat([reasoning(1, "hm")], { growing: 1, phase: "streaming" }));
      act(() => {
        vi.advanceTimersByTime(3200);
      });
      expect(screen.getByRole("button", { name: /Thinking.*3 s/ })).toBeTruthy();
      again(chat([reasoning(1, "hm")], { growing: null }));
      act(() => {
        vi.advanceTimersByTime(5000);
      });
      expect(screen.getByRole("button", { name: /Thought.*3 s/ })).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows only the label, without a toggle, when the endpoint sends no thinking text", () => {
    show(chat([reasoning(1, "")], { growing: 1, phase: "streaming" }));
    expect(screen.queryByRole("button", { name: /Thinking/ })).toBeNull();
    expect(screen.getByText(/^Thinking/)).toBeTruthy();
  });

  it("renders the thinking text as plain text, never as markup", () => {
    show(chat([reasoning(1, "<img src=x onerror=alert(1)> **b**")]));
    fireEvent.click(screen.getByRole("button", { name: /Thought/ }));
    expect(document.querySelector("img, strong")).toBeNull();
    expect(document.querySelector(".srx-ai__think-body")?.textContent).toBe("<img src=x onerror=alert(1)> **b**");
  });
});

describe("turn end", () => {
  const timeout: TurnError = { kind: "timeout", retryable: true, message: "x", category: null };

  it("keeps the text, shows the reason and a Retry that calls back", () => {
    const { onRetry } = show(chat([assistant(1, "so far")], { outcome: "failed", error: timeout, canRetry: true }));
    expect(screen.getByText("so far")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("The model endpoint did not answer in time.");
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(onRetry).toHaveBeenCalledOnce();
  });

  it("offers no Retry while a turn runs or when the error is not retryable", () => {
    show(chat([], { outcome: "failed", error: { ...timeout, retryable: false }, canRetry: false }));
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
    cleanup();
    show(chat([], { error: timeout, canRetry: true, phase: "streaming" }));
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("shows time and usage only when the endpoint gave usage", () => {
    show(chat([assistant(1, "a")], { outcome: "completed", usage: { inputTokens: 120, outputTokens: 45, elapsedMs: 2500 } }));
    expect(screen.getByText("In 120 · out 45 tokens · 2.5 s")).toBeTruthy();
    cleanup();
    show(chat([assistant(1, "a")], { outcome: "completed", usage: null }));
    expect(document.querySelector(".srx-ai__usage")).toBeNull();
  });
});
