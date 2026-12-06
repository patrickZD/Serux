import { describe, expect, it } from "vitest";

import type { Item } from "./api";
import { NOTE_MAX, TAGS, clampNote, finalAnswerIds, showsReasons, toggleKeyStep, toggleResult, toggleTag } from "./feedback";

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
  it("selects one result, takes it back (but leaves keyStep), and clears tags and note with it", () => {
    const none = { state: "none" as const, tags: [], keyStep: false, note: "" };

    const first = toggleResult(none, "resolved_full");
    expect(first).toEqual({ state: "resolved_full", tags: [], keyStep: false, note: "" });
    const withNote = { state: "not_resolved" as const, tags: ["inaccurate"], keyStep: true, note: "x" };
    const switched = toggleResult(withNote, "resolved_partial");
    expect(switched.state).toBe("resolved_partial");
    expect(switched.tags).toEqual(["inaccurate"]);
    expect(switched.keyStep).toBe(true);
    expect(toggleResult(switched, "resolved_partial")).toEqual({ ...none, keyStep: true });
  });

  it("clears tags when moving from a reason-eligible state to a non-eligible one", () => {
    const base = { state: "not_resolved" as const, tags: ["inaccurate"], keyStep: false, note: "" };

    expect(toggleResult(base, "resolved_full").tags).toEqual([]);
    expect(toggleResult(base, "off_topic").tags).toEqual([]);
    expect(toggleResult(base, "resolved_partial").tags).toEqual(["inaccurate"]);
  });

  it("toggles the key-step flag independently", () => {
    const none = { state: "none" as const, tags: [], keyStep: false, note: "" };
    expect(toggleKeyStep(none).keyStep).toBe(true);
    expect(toggleKeyStep(toggleKeyStep(none)).keyStep).toBe(false);
  });

  it("toggles a reason tag and keeps the fixed order", () => {
    const base = { state: "not_resolved" as const, tags: ["incomplete"], keyStep: false, note: "" };

    expect(toggleTag(base, "inaccurate").tags).toEqual(["inaccurate", "incomplete"]);
    expect(toggleTag(base, "incomplete").tags).toEqual([]);
    expect(TAGS).toEqual([
      "inaccurate",
      "incomplete",
      "too_vague",
      "not_actionable",
      "unclear_logic",
      "hard_to_read",
      "tone_or_safety",
      "other",
    ]);
  });

  it("showsReasons only for partial and not_resolved", () => {
    expect(showsReasons("resolved_partial")).toBe(true);
    expect(showsReasons("not_resolved")).toBe(true);
    expect(showsReasons("resolved_full")).toBe(false);
    expect(showsReasons("off_topic")).toBe(false);
    expect(showsReasons("none")).toBe(false);
  });

  it("cuts a note at the limit by characters, not bytes, and into one line", () => {
    expect(clampNote("好".repeat(NOTE_MAX + 5))).toHaveLength(NOTE_MAX);
    expect(clampNote("a\nb\tc")).toBe("a b c");
    expect(NOTE_MAX).toBe(200);
  });
});
