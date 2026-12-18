import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { ApprovalCard } from "./ApprovalCard";
import type { ApprovalCardData } from "./approval";

// DESIGN.md 3.2, AC-167, mockup figure 5: the card gives the command, why and
// what to expect, and the person's choices. R2 needs the tick first.

const card = (over: Partial<ApprovalCardData> = {}): ApprovalCardData => ({
  actionId: "a1",
  nonce: "n-1",
  callId: "call-1",
  connection: "c1",
  channel: "serial",
  risk: "R1",
  strong: false,
  command: "systemctl restart systemd-resolved",
  purpose: "DNS lookups fail; restart the resolver",
  expectedEffect: "Resolver restarts in about 1 s",
  rollback: null,
  dirty: false,
  canRemember: true,
  ...over,
});

beforeEach(async () => {
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

describe("ApprovalCard", () => {
  it("names the device and marks a card on a device linked from another tab (ADR-0069)", () => {
    render(<ApprovalCard card={card({ linkedDevice: "Thor B" })} target="b-com" onAnswer={vi.fn()} />);
    expect(screen.getByText("Thor B", { exact: false })).toBeTruthy();
    expect(screen.getByText("跨设备")).toBeTruthy();
  });

  it("shows no device row or mark for the conversation's own connection", () => {
    render(<ApprovalCard card={card()} target="a-ssh" onAnswer={vi.fn()} />);
    expect(screen.queryByText("跨设备")).toBeNull();
  });

  it("shows the command, purpose and expected effect, and nothing about rules", () => {
    render(<ApprovalCard card={card()} target="thor-dev · COM5" onAnswer={vi.fn()} />);
    expect(screen.getByText("systemctl restart systemd-resolved")).toBeTruthy();
    expect(screen.getByText(/DNS lookups fail/)).toBeTruthy();
    expect(screen.getByText(/about 1 s/)).toBeTruthy();
    expect(screen.queryByText(/规则/)).toBeNull();
  });

  it("shows the target and the level with a fixed one-line meaning", () => {
    render(<ApprovalCard card={card()} target="thor-dev · COM5" onAnswer={vi.fn()} />);
    expect(screen.getByText(/thor-dev · COM5/)).toBeTruthy();
    expect(screen.getByText(/串口/)).toBeTruthy();
    expect(screen.getByText("R1")).toBeTruthy();
    expect(screen.getByText("会改变设备状态，可以恢复")).toBeTruthy();
  });

  it("tells R0, R1 and R2 apart by level, one data-risk each", () => {
    const risks = ["R0", "R1", "R2"].map((risk) => {
      const { container, unmount } = render(
        <ApprovalCard card={card({ risk, strong: risk === "R2" })} target="x" onAnswer={vi.fn()} />,
      );
      const found = container.querySelector(".srx-ai__ap")?.getAttribute("data-risk");
      unmount();
      return found;
    });
    expect(risks).toEqual(["R0", "R1", "R2"]);
  });

  it("approve sends the nonce of the card back", () => {
    const onAnswer = vi.fn();
    render(<ApprovalCard card={card()} onAnswer={onAnswer} />);
    fireEvent.click(screen.getByRole("button", { name: "批准" }));
    expect(onAnswer).toHaveBeenCalledWith("a1", {
      kind: "approve",
      nonce: "n-1",
      acknowledged: false,
      edited: null,
    });
  });

  it("an R2 card cannot be approved until the tick, and Enter does not approve", () => {
    const onAnswer = vi.fn();
    render(
      <ApprovalCard card={card({ risk: "R2", strong: true, rollback: "boot from serial" })} onAnswer={onAnswer} />,
    );
    const approve = screen.getByRole("button", { name: "批准" }) as HTMLButtonElement;
    expect(approve.disabled).toBe(true);
    expect(screen.getByText(/boot from serial/)).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("group"), { key: "Enter" });
    fireEvent.click(approve);
    expect(onAnswer).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("checkbox"));
    expect(approve.disabled).toBe(false);
    fireEvent.click(approve);
    expect(onAnswer).toHaveBeenCalledWith("a1", expect.objectContaining({ acknowledged: true }));
  });

  it("edit and approve sends the changed command", () => {
    const onAnswer = vi.fn();
    render(<ApprovalCard card={card()} onAnswer={onAnswer} />);
    fireEvent.click(screen.getByRole("button", { name: "编辑后批准" }));
    const box = screen.getByRole("textbox", { name: "命令" });
    fireEvent.change(box, { target: { value: "systemctl restart unbound" } });
    fireEvent.click(screen.getByRole("button", { name: "批准" }));
    expect(onAnswer).toHaveBeenCalledWith("a1", expect.objectContaining({ edited: "systemctl restart unbound" }));
  });

  it("reject carries the reason", () => {
    const onAnswer = vi.fn();
    render(<ApprovalCard card={card()} onAnswer={onAnswer} />);
    fireEvent.change(screen.getByRole("textbox", { name: "拒绝理由" }), {
      target: { value: "wrong service" },
    });
    fireEvent.click(screen.getByRole("button", { name: "拒绝并附理由" }));
    expect(onAnswer).toHaveBeenCalledWith("a1", { kind: "reject", reason: "wrong service" });
  });

  it("marks uncommitted terminal input, and offers no 'ask again' on R2", () => {
    const { rerender } = render(<ApprovalCard card={card({ dirty: true })} onAnswer={vi.fn()} />);
    expect(screen.getByText(/终端有未提交的输入/)).toBeTruthy();
    expect(screen.getByText("本会话不再询问")).toBeTruthy();
    rerender(<ApprovalCard card={card({ risk: "R2", strong: true, canRemember: false })} onAnswer={vi.fn()} />);
    expect(screen.queryByText("本会话不再询问")).toBeNull();
  });

  it("answers once", () => {
    const onAnswer = vi.fn();
    render(<ApprovalCard card={card()} onAnswer={onAnswer} />);
    const approve = screen.getByRole("button", { name: "批准" });
    fireEvent.click(approve);
    fireEvent.click(approve);
    expect(onAnswer).toHaveBeenCalledTimes(1);
  });
});
