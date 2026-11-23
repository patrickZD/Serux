import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { applyEvent, emptyChat, fromSnapshot, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";
import { parseToolSummary, toolConnection } from "./toolSummary";

type Tool = Extract<Item, { kind: "tool_call" }>;

const tool = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 4,
  callId: "call-4",
  name: "read_terminal",
  input: '{"connection":"com:com5","view":"lines"}',
  state: "done",
  summary: "128 行",
  result: '<device_output untrusted="true">\nboot ok\n</device_output>',
  ...over,
});

function chat(items: Item[]): ChatState {
  return { ...emptyChat(), items };
}

function show(state: ChatState) {
  const view = render(<MessageList chat={state} onRetry={() => undefined} />);
  return (next: ChatState) => view.rerender(<MessageList chat={next} onRetry={() => undefined} />);
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("ToolCard", () => {
  it("goes from generating through running to done and then shows the tool, connection and count", () => {
    const again = show(chat([tool({ state: "generating", input: '{"conn', summary: "", result: undefined })]));
    const card = () => document.querySelector(".srx-ai__tool") as HTMLElement;
    expect(card().textContent).toContain("Generating");
    expect(screen.queryByRole("button", { name: "Show" })).toBeNull();

    again(chat([tool({ state: "running", summary: "", result: undefined })]));
    expect(card().textContent).toContain("Running");
    expect(card().textContent).toContain("com:com5");

    again(chat([tool()]));
    expect(card().textContent).toContain("Done");
    expect(card().textContent).toContain("read_terminal");
    expect(card().textContent).toContain("Lines: 128");
  });

  it("opens to the text the model got back and shows it as text, not markup", () => {
    const result = '<b>bold</b> <img src=x onerror="alert(1)"> sk-x';
    show(chat([tool({ result })]));
    expect(screen.queryByText(result)).toBeNull();
    const toggle = screen.getByRole("button", { name: "Show" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText(result)).toBeTruthy();
    expect(document.querySelector(".srx-ai__tool b, .srx-ai__tool img")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    expect(screen.queryByText(result)).toBeNull();
  });

  it("shows the start and the end of a long result and says so", () => {
    const long = `HEAD${"x".repeat(20000)}TAIL`;
    show(chat([tool({ result: long })]));
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    const body = document.querySelector(".srx-ai__tool-body")?.textContent ?? "";
    expect(body.startsWith("HEAD")).toBe(true);
    expect(body.endsWith("TAIL")).toBe(true);
    expect(body.length).toBeLessThan(9000);
    expect(screen.getByText(/showing the start and the end/)).toBeTruthy();
  });

  it("keeps the card of a restored conversation, with its result", () => {
    const state = fromSnapshot({
      conversation: "c1",
      seq: 5,
      phase: "idle",
      items: [tool({ summary: "", result: "stored text" })],
      canRetry: false,
      endpoint: null,
      contextUsed: 0,
      contextLimit: 1000,
    });
    show(state);
    expect(document.querySelector(".srx-ai__tool")?.textContent).toContain("Done");
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(screen.getByText("stored text")).toBeTruthy();
  });

  it("takes the finished card, with its result, from the completed event", () => {
    let s = fromSnapshot({
      conversation: "c1",
      seq: 1,
      phase: "streaming",
      items: [],
      canRetry: false,
      endpoint: null,
      contextUsed: 0,
      contextLimit: 1000,
    });
    const events = [
      { seq: 2, conversation: "c1", type: "item_started", item: tool({ state: "generating", summary: "", result: undefined }) },
      { seq: 3, conversation: "c1", type: "item_completed", item: tool({ result: "kept" }) },
    ] as const;
    for (const e of events) {
      const next = applyEvent(s, e as never);
      expect(next).not.toBe("resync");
      s = next as ChatState;
    }
    const item = s.items[0];
    expect(item?.kind === "tool_call" && item.result).toBe("kept");
  });
});

describe("toolSummary", () => {
  it("reads the count and the cut mark, and nothing from an error text", () => {
    expect(parseToolSummary("3 条命中")).toEqual({ unit: "hits", count: 3, cut: false });
    expect(parseToolSummary("2 个连接")).toEqual({ unit: "connections", count: 2, cut: false });
    expect(parseToolSummary("9 行，已截断，省略 40 字节")).toEqual({ unit: "lines", count: 9, cut: true });
    expect(parseToolSummary("该连接不属于本设备。")).toBeNull();
    expect(parseToolSummary("")).toBeNull();
  });

  it("finds the connection in readable arguments only", () => {
    expect(toolConnection('{"connection":"ssh:lab"}')).toBe("ssh:lab");
    expect(toolConnection('{"conn')).toBeNull();
    expect(toolConnection("{}")).toBeNull();
  });
});

describe("ToolCard: no explaining caption over what the model got", () => {
  it("shows the text itself, without a line saying it was sent to the model and redacted", () => {
    show(chat([tool()]));
    fireEvent.click(screen.getByRole("button", { name: /Show|Expand/ }));

    expect(screen.queryByText(/sent to the model|redacted/i)).toBeNull();
    expect(document.querySelector(".srx-ai__tool-body")?.textContent).toContain("boot ok");
  });

  it("still says so when the text shown is shortened", () => {
    show(chat([tool({ result: "x".repeat(60_000) })]));
    fireEvent.click(screen.getByRole("button", { name: /Show|Expand/ }));

    expect(document.querySelector(".srx-ai__hint")).not.toBeNull();
  });
});
