import { describe, expect, it } from "vitest";

import type { Item } from "./api";
import { timelineOf } from "./taskTimeline";

// DESIGN.md 3.6.4, AC-208: the index of one turn, read from its items. One summary per row, never
// the output; the order is the order the items arrived in.

const CTX = { live: true, awaiting: new Set<string>() };

const user = (itemId: number, refs: Extract<Item, { kind: "user" }>["refs"] = []): Item => ({
  kind: "user",
  itemId,
  text: "go",
  refs,
});

const tool = (
  itemId: number,
  name: string,
  state: "generating" | "running" | "asking" | "done" | "failed",
  input = "{}",
  result?: string,
): Item => ({ kind: "tool_call", itemId, callId: `c${itemId}`, name, input, state, summary: "", result });

const skillNotice = (itemId: number, text: string): Item => ({
  kind: "notice",
  itemId,
  notice: "skill_loaded",
  text,
});

describe("task timeline", () => {
  it("is empty for a turn that did nothing", () => {
    expect(timelineOf([user(1)], CTX, {})).toEqual({ skills: [], rows: [] });
  });

  it("lists the events of the last turn in order", () => {
    const items = [
      user(1),
      tool(2, "run_command", "done", '{"command":"old"}', "状态：succeeded，退出码：0"),
      user(3),
      skillNotice(4, "triage\t1\tbuiltin"),
      tool(5, "run_command", "done", '{"command":"uptime"}', "状态：succeeded，退出码：0\n耗时：12 ms\n判定：R0，规则 r1"),
      tool(6, "request_user_action", "done"),
    ];
    const timeline = timelineOf(items, CTX, {});
    expect(timeline.skills).toEqual(["triage"]);
    expect(timeline.rows.map((r) => r.kind)).toEqual(["skill", "action", "user_action"]);
    expect(timeline.rows.map((r) => r.itemId)).toEqual([4, 5, 6]);
  });

  it("gives an action row its command, level, decision, state, exit code and time", () => {
    const result = "状态：failed，退出码：2\n耗时：340 ms\n判定：R1，用户批准";
    const items = [user(1), tool(2, "run_command", "done", '{"command":"make"}', result)];
    const row = timelineOf(items, CTX, {}).rows[0];
    expect(row).toMatchObject({
      kind: "action",
      command: "make",
      risk: "R1",
      decision: "用户批准",
      state: "failed",
      exitCode: 2,
      durationMs: 340,
    });
  });

  it("has no exit code to show when the console gave none (RL-09)", () => {
    const result = "状态：completed\n耗时：5 ms";
    const items = [user(1), tool(2, "send_keys", "done", '{"keys":["Enter"]}', result)];
    const row = timelineOf(items, CTX, {}).rows[0];
    expect(row).toMatchObject({ state: "completed", exitCode: null });
  });

  it("never carries the output of an action", () => {
    const result = "状态：succeeded，退出码：0\n[stdout]\nSECRET-OUTPUT\n</device_output>";
    const items = [user(1), tool(2, "run_command", "done", '{"command":"cat x"}', result)];
    expect(JSON.stringify(timelineOf(items, CTX, {}))).not.toContain("SECRET-OUTPUT");
  });

  it("takes the level of a running action from the cards seen", () => {
    const items = [user(1), tool(2, "run_command", "running", '{"command":"reboot"}')];
    const row = timelineOf(items, CTX, { c2: "R2" }).rows[0];
    expect(row).toMatchObject({ state: "running", risk: "R2" });
  });

  it("says an action waits while its card is open", () => {
    const items = [user(1), tool(2, "run_command", "running", '{"command":"reboot"}')];
    const row = timelineOf(items, { live: true, awaiting: new Set(["c2"]) }, {}).rows[0];
    expect(row).toMatchObject({ state: "awaiting_approval" });
  });

  it("shows no command for a login", () => {
    const items = [user(1), tool(2, "login", "done", '{"credential":"vault:x"}', "状态：succeeded")];
    expect(timelineOf(items, CTX, {}).rows[0]).toMatchObject({ kind: "action", command: "" });
  });

  it("does not list readers such as wait_for", () => {
    const items = [user(1), tool(2, "wait_for", "done", '{"pattern":"x"}', "ok")];
    expect(timelineOf(items, CTX, {}).rows).toEqual([]);
  });

  it("lists each reference of the message by where it came from, without its text", () => {
    const refs = [
      { connection: "c1", fromLine: 10, count: 3 },
      { kind: "text" as const, label: "Local pwsh", text: "TOPSECRET" },
      { kind: "file" as const, id: "f1" },
      { kind: "image" as const, id: "i1" },
    ];
    const rows = timelineOf([user(1, refs)], CTX, {}).rows;
    expect(rows.map((r) => r.kind)).toEqual(["reference", "reference", "reference", "reference"]);
    expect(rows.map((r) => (r.kind === "reference" ? r.source : null))).toEqual(["record", "text", "file", "image"]);
    expect(JSON.stringify(rows)).not.toContain("TOPSECRET");
  });

  it("follows a question card from waiting to its end", () => {
    const waiting = [user(1), tool(2, "ask_user", "asking")];
    expect(timelineOf(waiting, CTX, {}).rows[0]).toMatchObject({ kind: "question", state: "waiting" });
    const skipped = [user(1), tool(2, "ask_user", "done", "{}", "状态：skipped\n")];
    expect(timelineOf(skipped, CTX, {}).rows[0]).toMatchObject({ kind: "question", state: "skipped" });
  });

  it("names a request_user_action by whether it still waits", () => {
    const open = [user(1), tool(2, "request_user_action", "asking")];
    expect(timelineOf(open, CTX, {}).rows[0]).toMatchObject({ kind: "user_action", state: "waiting" });
    const failed = [user(1), tool(2, "request_user_action", "failed")];
    expect(timelineOf(failed, CTX, {}).rows[0]).toMatchObject({ kind: "user_action", state: "failed" });
  });

  it("takes a Skill from a load_skill call too", () => {
    const result = '<skill name="boot" version="2" source="personal" untrusted="true">\nbody';
    const items = [user(1), tool(2, "load_skill", "done", '{"name":"boot"}', result)];
    const timeline = timelineOf(items, CTX, {});
    expect(timeline.skills).toEqual(["boot"]);
    expect(timeline.rows[0]).toMatchObject({ kind: "skill", name: "boot" });
  });

  it("shows a command the person ran with the run button as its own row (AC-44)", () => {
    const ran: Item = { kind: "notice", itemId: 3, notice: "user_run", text: "uname -a	0	1500" };
    const row = timelineOf([user(1), ran], CTX, {}).rows[0];
    expect(row).toEqual({ kind: "person_run", itemId: 3, command: "uname -a", exitCode: 0, durationMs: 1500 });
  });

  it("reads no exit code as none, never as 0 (RL-09), and skips a malformed notice", () => {
    const none: Item = { kind: "notice", itemId: 3, notice: "user_run", text: "ls		20" };
    expect(timelineOf([user(1), none], CTX, {}).rows[0]).toMatchObject({ exitCode: null, durationMs: 20 });
    const bad: Item = { kind: "notice", itemId: 4, notice: "user_run", text: "garbage" };
    expect(timelineOf([user(1), bad], CTX, {}).rows).toEqual([]);
  });
});

// DESIGN.md 3.6.4 (2026-12-09(c)): an action row names its target and whether it ran over the SSH
// exec channel, which decides between "Go to terminal" and "View in mirror bar".
describe("task timeline: target and channel of an action", () => {
  const rowOf = (input: string) => {
    const [row] = timelineOf([user(1), tool(2, "run_command", "done", input, "状态：succeeded，退出码：0")], CTX, {}).rows;
    return row as Extract<ReturnType<typeof timelineOf>["rows"][number], { kind: "action" }>;
  };

  it("takes the target from the connection argument", () => {
    expect(rowOf('{"command":"uptime","connection":"ssh:thor"}').connection).toBe("ssh:thor");
    expect(rowOf('{"command":"uptime"}').connection).toBeNull();
  });

  it("marks run_command with no channel or channel exec as exec, terminal as not", () => {
    expect(rowOf('{"command":"a"}').viaExec).toBe(true);
    expect(rowOf('{"command":"a","channel":"exec"}').viaExec).toBe(true);
    expect(rowOf('{"command":"a","channel":"terminal"}').viaExec).toBe(false);
  });

  it("never marks send_keys or login as exec", () => {
    const items = [user(1), tool(2, "send_keys", "done", '{"keys":"q"}'), tool(3, "login", "done", "{}")];
    const rows = timelineOf(items, CTX, {}).rows as Array<{ viaExec: boolean }>;
    expect(rows.map((r) => r.viaExec)).toEqual([false, false]);
  });
});
