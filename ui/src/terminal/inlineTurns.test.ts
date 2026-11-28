import { describe, expect, it } from "vitest";

import type { Item } from "../ai/api";
import { inlineTurns } from "./inlineTurns";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const reply = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });
const tool = (itemId: number, over: Partial<Extract<Item, { kind: "tool_call" }>> = {}): Item => ({
  kind: "tool_call",
  itemId,
  callId: `c${itemId}`,
  name: "read_terminal",
  input: "{}",
  state: "done",
  summary: "Read 40 lines of COM5",
  ...over,
});

// T149: the inline box shows the turns as plain text in a few lines (RL-15).
describe("inlineTurns", () => {
  it("keeps the questions and the replies in order", () => {
    expect(inlineTurns([user(1, "why?"), reply(2, "Because."), user(3, "and?"), reply(4, "Then.")])).toEqual([
      { kind: "question", id: 1, text: "why?" },
      { kind: "reply", id: 2, text: "Because." },
      { kind: "question", id: 3, text: "and?" },
      { kind: "reply", id: 4, text: "Then." },
    ]);
  });

  it("keeps a tool call as one step, to be labelled as the side panel labels it", () => {
    const done = tool(5);
    expect(inlineTurns([done])).toEqual([{ kind: "step", id: 5, item: done }]);
  });

  it("keeps a web question that waits for the person as the call itself", () => {
    const asking = tool(7, { name: "web_fetch", state: "asking", ask: { kind: "domain", subject: "docs.example.com" } });
    expect(inlineTurns([asking])).toEqual([{ kind: "ask", id: 7, item: asking }]);
  });

  it("leaves out the thinking, the notices and a reply with no text yet", () => {
    const items: Item[] = [
      { kind: "reasoning", itemId: 1, summary: "hmm", interrupted: false },
      { kind: "notice", itemId: 2, notice: "switched", text: "Model switched" },
      reply(3, ""),
    ];
    expect(inlineTurns(items)).toEqual([]);
  });
});
