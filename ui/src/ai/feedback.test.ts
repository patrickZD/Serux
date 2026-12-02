import { describe, expect, it } from "vitest";

import type { Item } from "./api";
import { NOTE_MAX, TAGS, clampNote, finalAnswerIds, toggleState, toggleTag } from "./feedback";

const user = (id: number): Item => ({ kind: "user", itemId: id, text: "q", refs: [] });
const said = (id: number, interrupted = false): Item => ({ kind: "assistant", itemId: id, text: "a", interrupted });
const call = (id: number): Item => ({
  kind: "tool_call",
  itemId: id,
  callId: `c${id}`,
  name: "read",
  input: "",
  state: "done",
  summary: "",
  result: "",
});

describe("finalAnswerIds", () => {
  it("is the last text of a turn: text between tool calls has no buttons", () => {
    const items = [user(1), said(2), call(3), said(4), user(5), said(6)];

    expect([...finalAnswerIds(items, true, null)]).toEqual([4, 6]);
  });

  it("leaves out a text the model is still writing and one that was cut off", () => {
    const items = [user(1), said(2, true), user(3), said(4)];

    expect([...finalAnswerIds(items, true, 4)]).toEqual([]);
  });

  it("waits for the turn to end before the last text counts, since a call may follow it", () => {
    const items = [user(1), said(2)];

    expect([...finalAnswerIds(items, false, null)]).toEqual([]);
    expect([...finalAnswerIds([...items, user(3)], false, null)]).toEqual([2]);
  });

  it("does not count a notice or reasoning as a call", () => {
    const items: Item[] = [
      user(1),
      said(2),
      { kind: "reasoning", itemId: 3, summary: "", interrupted: false },
      { kind: "notice", itemId: 4, notice: "context_near", text: "" },
    ];

    expect([...finalAnswerIds(items, true, null)]).toEqual([2]);
  });
});

describe("the choices of a rating", () => {
  it("selects one state, takes it back when it is clicked again, and clears tags and note with it", () => {
    const none = { state: "none" as const, tags: [], note: "" };

    const first = toggleState(none, "helpful");
    expect(first).toEqual({ state: "helpful", tags: [], note: "" });
    const switched = toggleState({ state: "helpful", tags: ["steps_right"], note: "x" }, "key_step");
    expect(switched).toEqual({ state: "key_step", tags: ["steps_right"], note: "x" });
    expect(toggleState({ state: "key_step", tags: ["steps_right"], note: "x" }, "key_step")).toEqual(none);
  });

  it("toggles a tag and keeps the fixed order", () => {
    const base = { state: "helpful" as const, tags: ["steps_right"], note: "" };

    expect(toggleTag(base, "root_cause_right").tags).toEqual(["root_cause_right", "steps_right"]);
    expect(toggleTag(base, "steps_right").tags).toEqual([]);
    expect(TAGS).toEqual([
      "root_cause_right",
      "steps_right",
      "skill_reusable",
      "model_wrong",
      "skill_not_applicable",
    ]);
  });

  it("cuts a note at the limit by characters, not bytes, and into one line", () => {
    expect(clampNote("好".repeat(NOTE_MAX + 5))).toHaveLength(NOTE_MAX);
    expect(clampNote("a\nb\tc")).toBe("a b c");
    expect(NOTE_MAX).toBe(200);
  });
});
