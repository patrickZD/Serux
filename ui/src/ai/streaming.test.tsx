import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { AiEventBody, Item } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { useFrameCoalesced } from "./useFrameCoalesced";

vi.mock("../device/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../device/api")>()),
  answerConsent: vi.fn().mockResolvedValue("send"),
}));

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string, interrupted = false): Item => ({
  kind: "assistant",
  itemId,
  text,
  interrupted,
});
const reasoning = (itemId: number, summary: string): Item => ({ kind: "reasoning", itemId, summary, interrupted: false });
const tool = (itemId: number, name: string, state: "generating" | "running" | "done" | "failed", input = ""): Item => ({
  kind: "tool_call",
  itemId,
  callId: `call-${itemId}`,
  name,
  input,
  state,
  summary: "",
});

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

async function mount(api: FakeAi) {
  render(
    <AiPanel
      api={api}
      deviceId="thor"
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
    />,
  );
  await screen.findByRole("textbox");
}

async function emit(api: FakeAi, ...bodies: AiEventBody[]) {
  await act(async () => {
    for (const b of bodies) {
      api.emit(b);
    }
  });
}

const frame = () =>
  act(async () => {
    await new Promise<void>((r) => requestAnimationFrame(() => r()));
  });

const order = () =>
  Array.from(document.querySelectorAll(".srx-ai__list [data-item]")).map((n) => Number(n.getAttribute("data-item")));

const started = { type: "turn_started", turn: 1, endpoint: "e", model: "m" } as const;

/** What the backend sends for one turn that is cut after two tool calls (AC-63, DESIGN.md 4.9.9). */
const acSequence = (): AiEventBody[] => [
  started,
  { type: "item_completed", item: user(1, "why is the link down?") },
  { type: "item_started", item: reasoning(2, "") },
  { type: "item_delta", itemId: 2, delta: "Check the cable first. " },
  { type: "item_delta", itemId: 2, delta: "Then the baud rate." },
  { type: "item_completed", item: reasoning(2, "Check the cable first. Then the baud rate.") },
  { type: "item_started", item: assistant(3, "") },
  { type: "item_delta", itemId: 3, delta: "Let me " },
  { type: "item_delta", itemId: 3, delta: "look." },
  { type: "item_completed", item: assistant(3, "Let me look.") },
  { type: "item_started", item: tool(4, "read_terminal", "generating") },
  { type: "item_delta", itemId: 4, delta: '{"lines":' },
  { type: "item_delta", itemId: 4, delta: "50}" },
  { type: "item_completed", item: tool(4, "read_terminal", "done", '{"lines":50}') },
  { type: "item_started", item: tool(5, "host_probe", "generating") },
  { type: "item_delta", itemId: 5, delta: '{"topic":"ports"}' },
  { type: "item_completed", item: tool(5, "host_probe", "done", '{"topic":"ports"}') },
  { type: "item_started", item: assistant(6, "") },
  { type: "item_delta", itemId: 6, delta: "The port is **busy** and the stre" },
  { type: "turn_failed", turn: 1, error: { kind: "network", retryable: true, message: "cut", category: null } },
];

describe("AC-63: a recorded turn through the event path", () => {
  it("shows the blocks in the order of the table and keeps what arrived when the stream is cut", async () => {
    const api = createFakeAi();
    await mount(api);
    await emit(api, ...acSequence());
    await frame();

    expect(order()).toEqual([1, 2, 3, 4, 5, 6]);
    expect(screen.getByText("Let me look.")).toBeTruthy();
    expect(document.querySelector('[data-item="2"] .srx-ai__think-toggle')?.getAttribute("aria-expanded")).toBe("false");
    expect(document.querySelectorAll(".srx-ai__tool")).toHaveLength(2);
    expect(document.querySelector('[data-item="6"] strong')?.textContent).toBe("busy");
    expect(document.querySelector('[data-item="6"]')?.textContent).toContain("and the stre");
    expect(screen.getByRole("alert").textContent).toContain("Could not reach the model endpoint.");
  });

  it("does not repeat finished items when the retry sends them again", async () => {
    const api = createFakeAi();
    await mount(api);
    await emit(api, ...acSequence());
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await emit(
      api,
      started,
      { type: "item_completed", item: tool(4, "read_terminal", "done", '{"lines":50}') },
      { type: "item_completed", item: assistant(3, "Let me look.") },
      { type: "item_started", item: assistant(7, "") },
      { type: "item_delta", itemId: 7, delta: "Retried answer." },
      { type: "item_completed", item: assistant(7, "Retried answer.") },
      { type: "turn_completed", turn: 2, stopReason: "end_turn", usage: null, elapsedMs: 500 },
    );
    await frame();

    expect(api.calls).toContain("retry");
    expect(order()).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("adds nothing after a stop, and marks the cut text", async () => {
    const api = createFakeAi();
    await mount(api);
    await emit(
      api,
      started,
      { type: "item_started", item: assistant(2, "") },
      { type: "item_delta", itemId: 2, delta: "half an" },
      { type: "turn_stopped", turn: 1 },
    );
    const before = document.querySelector(".srx-ai__list")?.innerHTML;
    await emit(
      api,
      { type: "item_delta", itemId: 2, delta: " answer" },
      { type: "item_started", item: assistant(3, "late") },
      { type: "item_completed", item: tool(4, "late_tool", "done") },
    );
    await frame();

    expect(document.querySelector(".srx-ai__list")?.innerHTML).toBe(before);
    expect(screen.getByText("half an")).toBeTruthy();
    expect(screen.getAllByText("Interrupted").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Stopped").length).toBeGreaterThan(0);
  });
});

describe("following the bottom", () => {
  /** Give the list element a fake geometry, since jsdom has no layout. */
  function geometry() {
    const el = document.querySelector(".srx-ai__list") as HTMLElement;
    const g = { scrollHeight: 1000, clientHeight: 200, scrollTop: 800 };
    for (const key of ["scrollHeight", "clientHeight", "scrollTop"] as const) {
      Object.defineProperty(el, key, {
        configurable: true,
        get: () => g[key],
        set: (v: number) => {
          g[key] = v;
        },
      });
    }
    return { el, g };
  }

  it("follows new content while at the bottom", async () => {
    const api = createFakeAi();
    await mount(api);
    const { g } = geometry();
    await emit(api, started, { type: "item_started", item: assistant(2, "") });
    g.scrollHeight = 1400;
    await emit(api, { type: "item_delta", itemId: 2, delta: "more" });
    await frame();

    expect(g.scrollTop).toBe(1400);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
  });

  it("stops following when the person scrolls up, shows the button, and the button resumes", async () => {
    const api = createFakeAi();
    await mount(api);
    const { el, g } = geometry();
    await emit(api, started, { type: "item_started", item: assistant(2, "") });

    g.scrollTop = 300;
    fireEvent.scroll(el);
    g.scrollHeight = 1400;
    await emit(api, { type: "item_delta", itemId: 2, delta: "more" });
    await frame();
    expect(g.scrollTop).toBe(300);

    const button = screen.getByRole("button", { name: "Jump to latest" });
    fireEvent.click(button);
    expect(g.scrollTop).toBe(1400);
    fireEvent.scroll(el);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();

    g.scrollHeight = 1800;
    await emit(api, { type: "item_delta", itemId: 2, delta: " again" });
    await frame();
    expect(g.scrollTop).toBe(1800);
  });

  it("counts a few pixels from the bottom as the bottom", async () => {
    const api = createFakeAi();
    await mount(api);
    const { el, g } = geometry();
    g.scrollTop = 790;
    fireEvent.scroll(el);
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
  });

  it("can be scrolled by keyboard: the list is focusable and named", async () => {
    await mount(createFakeAi());
    const list = screen.getByRole("region", { name: "Conversation" });
    expect(list.getAttribute("tabindex")).toBe("0");
  });
});

describe("live region", () => {
  it("announces an item when it completes, not on every delta", async () => {
    const api = createFakeAi();
    await mount(api);
    const live = () => document.querySelector(".srx-ai__sr")?.textContent ?? "";
    expect(document.querySelector(".srx-ai__sr")?.getAttribute("aria-live")).toBe("polite");

    await emit(api, started, { type: "item_started", item: assistant(2, "") });
    await emit(api, { type: "item_delta", itemId: 2, delta: "partial words" });
    await frame();
    expect(live()).toBe("");

    await emit(api, { type: "item_completed", item: assistant(2, "partial words done") });
    await frame();
    expect(live()).toBe("partial words done");
  });

  it("does not read out the items of a snapshot", async () => {
    const api = createFakeAi(blankSnapshot({ items: [user(1, "old"), assistant(2, "older answer")] }));
    await mount(api);
    expect(document.querySelector(".srx-ai__sr")?.textContent ?? "").toBe("");
  });

  it("keeps the thinking text out of it", async () => {
    const api = createFakeAi();
    await mount(api);
    await emit(
      api,
      started,
      { type: "item_started", item: reasoning(2, "") },
      { type: "item_completed", item: reasoning(2, "secret thoughts") },
    );
    await frame();
    expect(document.querySelector(".srx-ai__sr")?.textContent ?? "").toBe("");
  });
});

describe("one update per frame while text grows", () => {
  it("hands out far fewer values than there are deltas, and ends on the last one", async () => {
    const base = { ...emptyChat(), conversation: "c1", phase: "streaming" as const, growing: 2 };
    const seen = new Set<string>();
    const hook = renderHook(
      ({ text }: { text: string }) => {
        const shown = useFrameCoalesced({ ...base, items: [assistant(2, text)] });
        const item = shown?.items[0];
        seen.add(item?.kind === "assistant" ? item.text : "");
        return shown;
      },
      { initialProps: { text: "" } },
    );
    for (let i = 1; i <= 100; i += 1) {
      hook.rerender({ text: "x".repeat(i) });
    }
    expect(seen.size).toBeLessThanOrEqual(2);
    await frame();

    expect(hook.result.current?.items[0]).toEqual(assistant(2, "x".repeat(100)));
  });

  it("shows a change of structure at once: a new item, an end of turn", () => {
    const base: ChatState = { ...emptyChat(), conversation: "c1", phase: "streaming", growing: 2, items: [assistant(2, "a")] };
    const hook = renderHook(({ chat }) => useFrameCoalesced(chat), { initialProps: { chat: base } });
    hook.rerender({ chat: { ...base, phase: "idle", growing: null } });
    expect(hook.result.current?.phase).toBe("idle");
  });

  it("passes null through", () => {
    const hook = renderHook(() => useFrameCoalesced(null));
    expect(hook.result.current).toBeNull();
  });
});
