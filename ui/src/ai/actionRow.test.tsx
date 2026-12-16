import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";
import { ACTION_STATES } from "./actionStatus";

// DESIGN.md 3.5, 3.6.1, T140: an action is a step row with one of twelve states.
// Only `succeeded` is green. Opened, the row shows what was sent and what came back.

type Tool = Extract<Item, { kind: "tool_call" }>;

const ran = (status: string, exit: string): string =>
  `<device_output connection="ssh:lab" source="exec" untrusted="true">\n状态：${status}，${exit}\n耗时：812 ms\n判定：R1，用户批准（规则 dev-ask-x）\n[stdout]\nline one\nline two\n[stderr]\n\n</device_output>`;

const command = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 5,
  callId: "call-5",
  name: "run_command",
  input: JSON.stringify({ connection: "ssh:lab", command: "systemctl restart ssh" }),
  state: "done",
  summary: "succeeded，退出码 0",
  result: ran("succeeded", "退出码：0"),
  ...over,
});

function chat(items: Item[], live = false): ChatState {
  return { ...emptyChat(), items, phase: live ? "streaming" : "idle" };
}

function view(items: Item[], opts: { live?: boolean; awaiting?: string[] } = {}) {
  const ui = (list: Item[]) => (
    <MessageList chat={chat(list, opts.live ?? false)} onRetry={() => {}} onStop={() => {}} awaitingCalls={new Set(opts.awaiting ?? [])} />
  );
  const out = render(ui(items));
  return { ...out, update: (list: Item[]) => out.rerender(ui(list)) };
}

beforeEach(async () => {
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

describe("action rows", () => {
  // Figure 15 draws a finished step with its label and a green tick, no word for it
  // (maintainer 2026-11-28: "成功" is not in the figure).
  it("shows the command as the label and, when it succeeded, only the tick", () => {
    view([command()]);
    expect(screen.getByText("systemctl restart ssh")).toBeTruthy();
    expect(screen.queryByText("成功")).toBeNull();
    expect(document.querySelector(".srx-ai__stp-mt")).toBeNull();
    expect(document.querySelector(".srx-ai__stp-ok")).not.toBeNull();
  });

  it("says the state on the right for every other ending", () => {
    view([command({ result: ran("failed", "退出码：2") })]);
    expect(screen.getByText("已执行 · 退出码 2")).toBeTruthy();
    expect(document.querySelector(".srx-ai__stp-ok")).toBeNull();
  });

  it("draws succeeded green and every other state not green", () => {
    const sample: Record<string, Partial<Tool>> = {
      failed: { result: ran("failed", "退出码：2") },
      completed: { result: ran("completed", "退出码：不可得") },
      timed_out: { result: ran("timed_out", "退出码：不可得") },
      cancelled: { result: ran("cancelled", "退出码：不可得") },
      unknown: { result: ran("unknown", "退出码：不可得") },
      denied: { state: "failed", result: "错误：forbidden。命令未发送。" },
      rejected: { state: "failed", result: "错误：rejected_by_user。命令未发送。" },
    };
    const green = (): number => document.querySelectorAll(".srx-ai__stp-mt--ok, .srx-ai__stp-ok").length;
    view([command()]);
    expect(green()).toBe(1);
    cleanup();
    for (const over of Object.values(sample)) {
      view([command(over)]);
      expect(green()).toBe(0);
      cleanup();
    }
  });

  it("has a word for each of the twelve states", () => {
    expect(ACTION_STATES).toHaveLength(12);
  });

  it("says it waits for approval while a card of the call is open, with no Stop button", () => {
    view([command({ state: "running", result: undefined, summary: "" })], { live: true, awaiting: ["call-5"] });
    expect(screen.getByText("等待批准")).toBeTruthy();
  });

  it("says it runs once approved, and offers Stop", () => {
    view([command({ state: "running", result: undefined, summary: "" })], { live: true });
    expect(screen.getByText("执行中")).toBeTruthy();
    expect(screen.getByRole("button", { name: "停止" })).toBeTruthy();
  });

  it("opens to the command, level, source of the decision, exit code, time and the ends of the output", () => {
    view([command()]);
    fireEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.getAllByText("systemctl restart ssh").length).toBeGreaterThan(1);
    expect(screen.getByText("R1")).toBeTruthy();
    expect(screen.getByText("用户批准（规则 dev-ask-x）")).toBeTruthy();
    expect(screen.getByText("0")).toBeTruthy();
    expect(screen.getByText("812 ms")).toBeTruthy();
    expect(document.querySelector(".srx-ai__stp-body pre")?.textContent).toContain("line one");
  });

  it("says the exit code was not obtained when the console cannot give one", () => {
    view([command({ result: ran("completed", "退出码：不可得") })]);
    fireEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.getByText("未获取到退出码")).toBeTruthy();
  });

  // DESIGN.md 3.5: the command ran to its end and the program reported a non-zero code. That is
  // a result, drawn in the caution color; red is kept for what Serux could not carry out.
  it("says a command with a non-zero code ran, in the caution color and not in red", () => {
    view([command({ result: ran("failed", "退出码：1") })]);
    const meta = screen.getByText("已执行 · 退出码 1");
    expect(meta.className).toContain("srx-ai__stp-mt--caution");
    expect(meta.className).not.toContain("srx-ai__stp-mt--fail");
  });

  it("keeps red for a login that failed, which has no exit code", () => {
    view([command({ name: "login", state: "failed", result: "错误：auth_failed。认证失败。" })]);
    const meta = screen.getByText("失败");
    expect(meta.className).toContain("srx-ai__stp-mt--fail");
  });

  it("says a key press was sent, because it has no result to wait for", () => {
    const keys = command({
      name: "send_keys",
      input: JSON.stringify({ connection: "ssh:lab", keys: ["ctrl_c"] }),
      result: "动作：a1\n状态：unknown\n控制台现在的状态：shell_idle\n判定：R1，自动允许\n",
    });
    view([keys]);
    expect(screen.getByText("已发送")).toBeTruthy();
    expect(screen.queryByText("结果未知")).toBeNull();
    fireEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.queryByText("退出码")).toBeNull();
    expect(screen.queryByText("未获取到退出码")).toBeNull();
  });

  it("gives the reason on an unknown result, in words", () => {
    const result = ran("unknown", "退出码：不可得").replace("耗时", "原因：write_failed\n耗时");
    view([command({ result })]);
    fireEvent.click(screen.getByRole("button", { expanded: false }));
    expect(screen.getByText(/串口 2 秒内未接收数据/)).toBeTruthy();
  });

  it("shows reboot_detected as a device-rebooted label instead of unknown", () => {
    const result = ran("unknown", "退出码：不可得").replace("耗时", "原因：reboot_detected\n耗时");
    view([command({ result })]);
    expect(screen.getByText("设备重启")).toBeTruthy();
    expect(screen.queryByText("结果未知")).toBeNull();
  });

  it("shows a login without its credential reference", () => {
    const login = command({
      name: "login",
      input: JSON.stringify({ connection: "com:com5", credential_ref: "cred://lab/secret-ref" }),
      result: "动作：a1\n状态：succeeded\n控制台现在的状态：shell_idle\n判定：R1，用户批准\n",
    });
    const { container } = view([login]);
    expect(container.textContent).not.toContain("cred://");
  });

  it("announces the end of an action once, and nothing for one that was already finished", () => {
    const running = command({ state: "running", result: undefined, summary: "" });
    const { update } = view([running], { live: true });
    expect(document.querySelector(".srx-ai__stp-sr")?.textContent ?? "").toBe("");
    act(() => update([command()]));
    expect(document.querySelector(".srx-ai__stp-sr")?.textContent).toContain("成功");
    cleanup();
    view([command()]);
    expect(document.querySelector(".srx-ai__stp-sr")?.textContent ?? "").toBe("");
  });
});
