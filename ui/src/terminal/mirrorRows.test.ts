import { describe, expect, it } from "vitest";

import type { Item } from "../ai/api";
import { mirrorTurnsOf, summaryOf, type MirrorContext } from "./mirrorRows";

// DESIGN.md 3.1.20, AC-212: one row per exec action of this connection, grouped by turn.
const CONN = "ssh:10-0-0-1";

function user(itemId: number): Item {
  return { kind: "user", itemId, text: "go", refs: [] };
}

function call(
  itemId: number,
  callId: string,
  command: string,
  state: "running" | "done" | "failed",
  result?: string,
  connection = CONN,
): Item {
  return {
    kind: "tool_call",
    itemId,
    callId,
    name: "run_command",
    input: JSON.stringify({ connection, command }),
    state,
    summary: "",
    result,
  };
}

function terminal(itemId: number, callId: string, command: string): Item {
  return {
    kind: "tool_call",
    itemId,
    callId,
    name: "run_command",
    input: JSON.stringify({ connection: CONN, command, channel: "terminal" }),
    state: "done",
    summary: "",
    result: OK,
  };
}

const OK = "状态：succeeded，退出码：0\n耗时：64 ms\n[stdout]\nhi";
const TIMEOUT = "状态：timed_out，退出码：不可得\n耗时：30000 ms\n[stdout]\n";

function ctx(over: Partial<MirrorContext> = {}): MirrorContext {
  return { connection: CONN, live: true, awaiting: new Set(), ...over };
}

describe("mirrorTurnsOf", () => {
  it("lists the exec actions of this connection with state, command and time", () => {
    const turns = mirrorTurnsOf([user(1), call(2, "c1", "uname -a", "done", OK)], ctx());
    expect(turns).toHaveLength(1);
    expect(turns[0]?.rows).toEqual([
      { callId: "c1", itemId: 2, command: "uname -a", state: "succeeded", durationMs: 64, exitCode: 0 },
    ]);
  });

  it("leaves out actions of another connection and calls that are not exec", () => {
    const items = [
      user(1),
      call(2, "c1", "uname -a", "done", OK),
      call(3, "c2", "ls", "done", OK, "ssh:other"),
      terminal(4, "c9", "date"),
    ];
    const rows = mirrorTurnsOf(items, ctx()).flatMap((t) => t.rows);
    expect(rows.map((r) => r.callId)).toEqual(["c1"]);
  });

  it("shows a running call as running and one with an open card as waiting", () => {
    const items = [user(1), call(2, "c1", "sleep 5", "running"), call(3, "c2", "reboot", "running")];
    const rows = mirrorTurnsOf(items, ctx({ awaiting: new Set(["c2"]) }))[0]?.rows ?? [];
    expect(rows.map((r) => r.state)).toEqual(["running", "awaiting_approval"]);
  });

  it("shows a call that waits for approval before it has sent anything", () => {
    const items = [user(1), call(2, "c7", "reboot", "running")];
    const rows = mirrorTurnsOf(items, ctx({ awaiting: new Set(["c7"]) }))[0]?.rows;
    expect(rows?.map((r) => r.state)).toEqual(["awaiting_approval"]);
  });

  it("groups by turn; only the last turn can still be open", () => {
    const items = [
      user(1),
      call(2, "c1", "a", "done", OK),
      user(3),
      call(4, "c2", "b", "running"),
    ];
    const turns = mirrorTurnsOf(items, ctx());
    expect(turns.map((t) => [t.id, t.done])).toEqual([
      [1, true],
      [3, false],
    ]);
  });

  it("a turn is done once the conversation is no longer live", () => {
    const items = [user(1), call(2, "c1", "a", "running")];
    expect(mirrorTurnsOf(items, ctx({ live: false }))[0]?.done).toBe(true);
  });

  it("has no turn when the connection has no exec action", () => {
    expect(mirrorTurnsOf([user(1)], ctx())).toEqual([]);
  });
});

describe("summaryOf", () => {
  it("counts the commands and each end state", () => {
    const items = [
      user(1),
      call(2, "c1", "a", "done", OK),
      call(3, "c2", "b", "done", OK),
      call(4, "c3", "c", "done", TIMEOUT),
    ];
    const rows = mirrorTurnsOf(items, ctx({ live: false }))[0]?.rows ?? [];
    expect(summaryOf(rows)).toEqual({ total: 3, counts: { succeeded: 2, timed_out: 1 } });
  });
});
