import { describe, expect, it } from "vitest";

import { ACTION_STATES, actionDetail, actionState, isAction, stateTone, type ActionState } from "./actionStatus";
import type { Item } from "./api";

// DESIGN.md 3.5: twelve states, and only `succeeded` is green. The window reads
// the state from what the backend wrote into the result (the status line of
// `exec_result.rs`), never from the model's words.

type Tool = Extract<Item, { kind: "tool_call" }>;

const call = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 1,
  callId: "c1",
  name: "run_command",
  input: JSON.stringify({ connection: "ssh:lab", command: "systemctl restart ssh" }),
  state: "done",
  summary: "",
  ...over,
});

const ran = (status: string, exit: string, more = ""): string =>
  `<device_output connection="ssh:lab" source="exec" untrusted="true">\n状态：${status}，${exit}\n耗时：812 ms\n判定：R1，用户批准（规则 dev-ask-x）\n${more}[stdout]\nline one\nline two\n[stderr]\n\n</device_output>`;

const live = { live: true, awaiting: false };

describe("isAction", () => {
  it("covers the tools that send bytes, and not the readers", () => {
    expect(["run_command", "send_keys", "login"].every(isAction)).toBe(true);
    expect(["read_terminal", "wait_for", "web_fetch", "request_user_action"].some(isAction)).toBe(false);
  });
});

describe("actionState", () => {
  it("is proposed while the arguments stream in", () => {
    expect(actionState(call({ state: "generating", input: "{" }), live)).toBe("proposed");
  });

  it("is awaiting_approval while a card of the call is open, and running when none is", () => {
    expect(actionState(call({ state: "running" }), { live: true, awaiting: true })).toBe("awaiting_approval");
    expect(actionState(call({ state: "running" }), live)).toBe("running");
  });

  it("reads the status line of a finished command", () => {
    const states: Array<[string, string, ActionState]> = [
      ["succeeded", "退出码：0", "succeeded"],
      ["failed", "退出码：2", "failed"],
      ["completed", "退出码：不可得", "completed"],
      ["timed_out", "退出码：不可得", "timed_out"],
      ["cancelled", "退出码：不可得", "cancelled"],
      ["unknown", "退出码：不可得", "unknown"],
    ];
    for (const [word, exit, want] of states) {
      expect(actionState(call({ result: ran(word, exit) }), live)).toBe(want);
    }
  });

  it("never shows success without an exit code (RL-09)", () => {
    expect(actionState(call({ result: ran("succeeded", "退出码：不可得") }), live)).toBe("unknown");
  });

  it("maps a command that was not sent to denied or rejected", () => {
    const err = (code: string) => call({ state: "failed", result: `错误：${code}。命令未发送。` });
    expect(actionState(err("rejected_by_user"), live)).toBe("rejected");
    expect(actionState(err("user_cancelled"), live)).toBe("rejected");
    for (const code of ["observe_mode", "console_state", "forbidden", "rule_denied", "busy", "audit_failed"]) {
      expect(actionState(err(code), live)).toBe("denied");
    }
  });

  it("reads a login that failed to authenticate as failed", () => {
    const item = call({ name: "login", state: "failed", result: "错误：auth_failed。登录没有成功。" });
    expect(actionState(item, live)).toBe("failed");
  });

  it("reads send_keys and login results, which have no device_output wrapper", () => {
    const text = "动作：a1\n状态：succeeded\n控制台现在的状态：shell_idle\n判定：R1，用户批准\n";
    expect(actionState(call({ name: "send_keys", result: text }), live)).toBe("succeeded");
  });

  it("a call left without a result after the turn ended is cancelled before it was sent and unknown after", () => {
    expect(actionState(call({ state: "generating" }), { live: false, awaiting: false })).toBe("cancelled");
    expect(actionState(call({ state: "running" }), { live: false, awaiting: false })).toBe("unknown");
  });

  it("a call that failed without a code did not run: it is denied, not unknown", () => {
    const item = call({ state: "failed", result: "当前对话没有关联设备，没有可读取的终端。" });
    expect(actionState(item, live)).toBe("denied");
  });

  it("a refusal for want of a device is denied", () => {
    const item = call({ state: "failed", result: "错误：no_device。这条消息发送时没有选中设备的标签页。" });
    expect(actionState(item, live)).toBe("denied");
  });

  it("an unreadable status is unknown, never succeeded", () => {
    expect(actionState(call({ result: "something else" }), live)).toBe("unknown");
  });
});

describe("stateTone", () => {
  it("has a tone for each of the twelve states, and only succeeded is green", () => {
    expect(ACTION_STATES).toHaveLength(12);
    const green = ACTION_STATES.filter((s) => stateTone(s) === "ok");
    expect(green).toEqual(["succeeded"]);
  });
});

describe("actionDetail", () => {
  it("gives the command, the output ends, exit code, time, level and where the decision came from", () => {
    const d = actionDetail(call({ result: ran("succeeded", "退出码：0") }));
    expect(d.command).toBe("systemctl restart ssh");
    expect(d.exitCode).toBe(0);
    expect(d.durationMs).toBe(812);
    expect(d.risk).toBe("R1");
    expect(d.decision).toBe("用户批准（规则 dev-ask-x）");
    expect(d.output).toContain("line one");
  });

  it("has no exit code when the console cannot give one", () => {
    const d = actionDetail(call({ result: ran("completed", "退出码：不可得") }));
    expect(d.exitCode).toBeNull();
  });

  it("reads the reason the backend gave when the result is unknown", () => {
    const withReason = (reason: string) =>
      ran("unknown", "退出码：不可得").replace("耗时", `原因：${reason}\n耗时`);
    expect(actionDetail(call({ result: withReason("write_failed") })).reason).toBe("write_failed");
    expect(actionDetail(call({ result: withReason("reboot_detected") })).reason).toBe("reboot_detected");
    expect(actionDetail(call({ result: ran("succeeded", "退出码：0") })).reason).toBeNull();
  });

  // 2026-12-04: a command cut off by its timeout still shows what it printed (DESIGN.md 4.7.2).
  it("shows what a timed-out command printed before it was cut off", () => {
    const result = ran("timed_out", "退出码：不可得").replace("耗时", "原因：timeout\n耗时");
    const d = actionDetail(call({ result }));
    expect(d.exitCode).toBeNull();
    expect(d.reason).toBe("timeout");
    expect(d.output).toContain("line one");
  });

  it("has no exit code to show for a key press, which never has one", () => {
    const result = "动作：act-1\n状态：unknown\n控制台现在的状态：shell_idle\n判定：R1，自动允许\n";
    const keys = actionDetail(call({ name: "send_keys", input: JSON.stringify({ connection: "c", keys: ["ctrl_c"] }), result }));
    expect(keys.expectsExit).toBe(false);
    expect(actionDetail(call({ result: ran("completed", "退出码：不可得") })).expectsExit).toBe(true);
  });

  it("shows keys as typed and never the credential reference of a login", () => {
    const keys = actionDetail(call({ name: "send_keys", input: JSON.stringify({ connection: "c", keys: ["ctrl_c", "enter"] }) }));
    expect(keys.command).toBe("ctrl_c enter");
    const login = actionDetail(call({ name: "login", input: JSON.stringify({ connection: "c", credential_ref: "cred://x/y" }) }));
    expect(login.command).toBe("");
  });
});
