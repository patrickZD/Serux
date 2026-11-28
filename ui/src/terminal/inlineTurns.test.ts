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
    expect(inlineTurns([user(1, "why?"), reply(2, "Because."), user(3, "and?"), reply(4, "Then.")], null)).toEqual([
      { kind: "question", id: 1, text: "why?" },
      { kind: "reply", id: 2, text: "Because.", growing: false },
      { kind: "question", id: 3, text: "and?" },
      { kind: "reply", id: 4, text: "Then.", growing: false },
    ]);
  });

  it("keeps a tool call as one step, to be labelled as the side panel labels it", () => {
    const done = tool(5);
    expect(inlineTurns([done], null)).toEqual([{ kind: "step", id: 5, item: done }]);
  });

  it("keeps a web question that waits for the person as the call itself", () => {
    const asking = tool(7, { name: "web_fetch", state: "asking", ask: { kind: "domain", subject: "docs.example.com" } });
    expect(inlineTurns([asking], null)).toEqual([{ kind: "ask", id: 7, item: asking }]);
  });

  // The side panel shows the model thinking and the reply as it is written; so does the box
  // (maintainer 2026-11-28).
  it("keeps the thinking, and marks the one still being written", () => {
    const items: Item[] = [{ kind: "reasoning", itemId: 1, summary: "hmm", interrupted: false }];
    expect(inlineTurns(items, null)).toEqual([{ kind: "thinking", id: 1, summary: "hmm", growing: false }]);
    expect(inlineTurns(items, 1)).toEqual([{ kind: "thinking", id: 1, summary: "hmm", growing: true }]);
  });

  it("marks the reply being written, and keeps a reply with no text yet while it is", () => {
    expect(inlineTurns([reply(3, "")], 3)).toEqual([{ kind: "reply", id: 3, text: "", growing: true }]);
    expect(inlineTurns([reply(3, "so far")], 3)).toEqual([{ kind: "reply", id: 3, text: "so far", growing: true }]);
    expect(inlineTurns([reply(3, "done")], null)).toEqual([{ kind: "reply", id: 3, text: "done", growing: false }]);
  });

  it("leaves out the notices and a finished reply with no text", () => {
    const items: Item[] = [{ kind: "notice", itemId: 2, notice: "switched", text: "Model switched" }, reply(3, "")];
    expect(inlineTurns(items, null)).toEqual([]);
  });
});
