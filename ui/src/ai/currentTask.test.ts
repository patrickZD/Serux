import { describe, expect, it } from "vitest";

import type { Item } from "./api";
import { currentTaskOf, rememberRisks } from "./currentTask";

const user = (itemId: number): Item => ({ kind: "user", itemId, text: "hi", refs: [] });

const call = (
  itemId: number,
  name: string,
  state: "generating" | "running" | "asking" | "done" | "failed",
  input: string,
  result?: string,
): Item => ({ kind: "tool_call", itemId, callId: `c${itemId}`, name, input, state, summary: "", result });

const skillNotice = (itemId: number, text: string): Item => ({
  kind: "notice",
  itemId,
  notice: "skill_loaded",
  text,
});

describe("current task (DESIGN.md 3.6.4, AC-207)", () => {
  it("is empty when no action runs and no Skill was loaded", () => {
    expect(currentTaskOf([user(1)], {})).toEqual({ skill: null, action: null });
  });

  it("shows the command and the risk of the running action", () => {
    const items = [user(1), call(2, "run_command", "running", '{"command":"ls /"}')];
    const task = currentTaskOf(items, { c2: "R1" });
    expect(task.action).toEqual({ callId: "c2", command: "ls /", risk: "R1" });
  });

  it("leaves the risk empty when nothing has said it yet", () => {
    const items = [user(1), call(2, "run_command", "running", '{"command":"ls /"}')];
    expect(currentTaskOf(items, {}).action?.risk).toBeNull();
  });

  it("follows the action that runs now, not an earlier finished one", () => {
    const items = [
      user(1),
      call(2, "run_command", "done", '{"command":"a"}', "状态：succeeded，退出码：0\n判定：R0，规则"),
      call(3, "run_command", "running", '{"command":"b"}'),
    ];
    expect(currentTaskOf(items, {}).action?.command).toBe("b");
  });

  it("shows only the Skill between two actions", () => {
    const items = [
      user(1),
      skillNotice(2, "triage\t1.0\tbuiltin"),
      call(3, "run_command", "done", '{"command":"a"}', "状态：succeeded，退出码：0"),
    ];
    expect(currentTaskOf(items, {})).toEqual({ skill: "triage", action: null });
  });

  it("takes the Skill of a load_skill call of this turn", () => {
    const result = '<skill name="boot" version="2" source="personal" untrusted="true">\nbody';
    const items = [user(1), call(2, "load_skill", "done", '{"name":"boot"}', result)];
    expect(currentTaskOf(items, {}).skill).toBe("boot");
  });

  it("ignores a Skill and an action of an earlier turn", () => {
    const items = [
      user(1),
      skillNotice(2, "old\t\tbuiltin"),
      call(3, "run_command", "running", '{"command":"x"}'),
      user(4),
    ];
    expect(currentTaskOf(items, {})).toEqual({ skill: null, action: null });
  });

  it("does not count readers such as wait_for as the current action", () => {
    const items = [user(1), call(2, "wait_for", "running", '{"pattern":"x"}')];
    expect(currentTaskOf(items, {}).action).toBeNull();
  });

  it("shows keys as text and never a login's credential reference", () => {
    const keys = [user(1), call(2, "send_keys", "running", '{"keys":["Ctrl-C"]}')];
    expect(currentTaskOf(keys, {}).action?.command).toBe("Ctrl-C");
    const login = [user(1), call(2, "login", "running", '{"credential":"vault:secret"}')];
    expect(currentTaskOf(login, {}).action?.command).toBe("");
  });
});

describe("remembered risks", () => {
  const card = (callId: string, risk: string) => ({ callId, risk });

  it("keeps the level of a card after the card closed", () => {
    const first = rememberRisks({}, [card("c2", "R2")]);
    expect(rememberRisks(first, [])).toEqual({ c2: "R2" });
  });

  it("returns the same object when nothing is new", () => {
    const first = rememberRisks({}, [card("c2", "R2")]);
    expect(rememberRisks(first, [card("c2", "R2")])).toBe(first);
  });
});
