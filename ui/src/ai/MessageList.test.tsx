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

  it("shows nothing at all when there are no items: no hint text in the empty conversation", () => {
    const { view } = show(chat([]));
    expect(view.container.querySelector(".srx-ai__empty")).toBeNull();
    expect(view.container.textContent).toBe("");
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

  // The rows themselves are tested in steps.test.tsx (DESIGN.md 3.6.1, figure 15).
  it("draws one step row per tool call, running or done", () => {
    show(chat([tool(1, "read_terminal", "generating"), tool(2, "host_probe", "done")], { phase: "streaming" }));
    const rows = document.querySelectorAll(".srx-ai__stp");
    expect(rows).toHaveLength(2);
    expect(within(rows[0] as HTMLElement).getByText("Read terminal")).toBeTruthy();
    expect(rows[0]?.querySelector(".srx-ai__stp-spin")).not.toBeNull();
    expect(within(rows[1] as HTMLElement).getByText("host_probe")).toBeTruthy();
    expect(rows[1]?.querySelector("svg[data-icon='stepCheck']")).not.toBeNull();
  });

  it("shows the notice lines", () => {
    show(chat([{ kind: "notice", itemId: 9, notice: "compacted", text: "" }]));
    expect(screen.getByText("Earlier content was condensed")).toBeTruthy();
  });

  it("says nothing when the endpoint was switched: the picker above the box already shows it", () => {
    show(chat([{ kind: "notice", itemId: 3, notice: "switched", text: "AI" }]));
    expect(screen.queryByText(/another endpoint/i)).toBeNull();
    expect(document.querySelector(".srx-ai__notice")).toBeNull();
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
  // Figure 15: folded, it is the arrow and the label only, no line of the text.
  it("is collapsed by default to a toggle with no part of the text", () => {
    show(chat([reasoning(1, "First idea\nsecond line of thought")]));
    const toggle = screen.getByRole("button", { name: /Thinking|Thought/ });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(screen.queryByText(/First idea/)).toBeNull();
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

describe("MessageList who line (mockup figure 5)", () => {
  const at = (h: number, m: number, s: number) => new Date(2026, 10, 16, h, m, s).getTime();
  const whoOf = (id: number) => document.querySelector(`[data-item="${id}"] .srx-ai__who`)?.textContent;

  it("writes FAE with the local date and time for a user message", () => {
    show(chat([user(1, "q")], { meta: { 1: { at: at(10, 4, 8), model: null } } }));
    expect(whoOf(1)).toBe("FAE 2026-11-16 10:04:08");
  });

  it("writes AI with time and model for an assistant message", () => {
    show(chat([assistant(2, "a")], { meta: { 2: { at: at(10, 4, 12), model: "claude-opus-5-5" } } }));
    expect(whoOf(2)).toBe("AI 2026-11-16 10:04:12 · claude-opus-5-5");
  });

  it("pads single-digit parts", () => {
    show(chat([user(1, "q")], { meta: { 1: { at: at(1, 2, 3), model: null } } }));
    expect(whoOf(1)).toBe("FAE 2026-11-16 01:02:03");
  });

  it("shows only the role for restored items without metadata", () => {
    show(chat([user(1, "q"), assistant(2, "a")]));
    expect(whoOf(1)).toBe("FAE");
    expect(whoOf(2)).toBe("AI");
  });

  it("shows time without a model when the model is unknown", () => {
    show(chat([assistant(2, "a")], { meta: { 2: { at: at(10, 4, 12), model: null } } }));
    expect(whoOf(2)).toBe("AI 2026-11-16 10:04:12");
  });

  it("marks the user message without a bubble: no frame class, only the role modifier", () => {
    show(chat([user(1, "q")]));
    const el = document.querySelector('[data-item="1"]');
    expect(el?.className).toBe("srx-ai__msg srx-ai__msg--user");
  });

  it("does not redraw an item when only another item's metadata changes", () => {
    const a = user(1, "q");
    const b = assistant(2, "x");
    const first = chat([a, b], { meta: { 1: { at: 1, model: null } } });
    const { again } = show(first);
    const node = document.querySelector('[data-item="1"] .srx-ai__who');
    again({ ...first, meta: { ...first.meta, 2: { at: 5, model: "m" } } });
    expect(document.querySelector('[data-item="1"] .srx-ai__who')).toBe(node);
  });
});

describe("MessageList output limit notice", () => {
  const cut = (): Item[] => [
    user(1, "explain"),
    assistant(2, "first half"),
    { kind: "notice", itemId: 3, notice: "output_limit", text: "" },
  ];

  it("says the answer was cut off and offers Continue answer on the newest notice", () => {
    const onContinueAnswer = vi.fn();
    render(<MessageList chat={chat(cut())} onRetry={vi.fn()} onContinueAnswer={onContinueAnswer} />);

    expect(screen.getByText(/reached the output limit/i)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Continue answer" }));
    expect(onContinueAnswer).toHaveBeenCalledTimes(1);
  });

  it("offers nothing once a later message follows it", () => {
    const items = [...cut(), user(4, "go on"), assistant(5, "second half")];
    render(<MessageList chat={chat(items)} onRetry={vi.fn()} onContinueAnswer={vi.fn()} />);

    expect(screen.queryByRole("button", { name: "Continue answer" })).toBeNull();
  });

  it("offers nothing while a turn is running", () => {
    render(
      <MessageList chat={chat(cut(), { phase: "streaming" })} onRetry={vi.fn()} onContinueAnswer={vi.fn()} />,
    );

    expect(screen.queryByRole("button", { name: "Continue answer" })).toBeNull();
  });
});
