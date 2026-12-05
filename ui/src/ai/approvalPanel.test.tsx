import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { AiApi } from "./api";
import { ApprovalStack } from "./ApprovalStack";
import { useApprovals } from "./useApprovals";
import { useConversation } from "./useConversation";
import { createFakeAi } from "./fakeApi";
import type { ApprovalEvent } from "./approval";

// AC-167: a card waits until it is answered or stopped; an answer goes to the
// backend with the nonce of the card shown.

function Stack({ api, connectionName }: { api: AiApi; connectionName?: (id: string) => string | null }) {
  const conv = useConversation(api, null, false, 0);
  const approvals = useApprovals(conv);
  return <ApprovalStack approvals={approvals} connectionName={connectionName} />;
}

const open = (over: Partial<Extract<ApprovalEvent, { kind: "open" }>> = {}): ApprovalEvent => ({
  kind: "open",
  key: null,
  actionId: "a1",
  nonce: "n-1",
  callId: "call-1",
  connection: "c1",
  channel: "serial",
  risk: "R1",
  strong: false,
  command: "systemctl restart unbound",
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: true,
  chat: null,
  ...over,
});

beforeEach(async () => {
  localStorage.setItem("serux.language", "zh");
  await initI18n({ navigatorLanguages: ["zh-CN"] });
});
afterEach(cleanup);

describe("ApprovalStack", () => {
  it("shows an opened card and removes it when the backend closes it", async () => {
    const fake = createFakeAi();
    render(<Stack api={fake} />);
    await act(async () => {});
    act(() => fake.emitApproval(open()));
    expect(screen.getByText("systemctl restart unbound")).toBeTruthy();
    act(() => fake.emitApproval({ kind: "closed", actionId: "a1", key: null }));
    expect(screen.queryByText("systemctl restart unbound")).toBeNull();
  });

  it("sends the answer and takes the card away", async () => {
    const fake = createFakeAi();
    render(<Stack api={fake} />);
    await act(async () => {});
    act(() => fake.emitApproval(open()));
    fireEvent.click(screen.getByRole("button", { name: "批准" }));
    expect(fake.approvalAnswers).toEqual([
      { key: null, actionId: "a1", answer: { kind: "approve", nonce: "n-1", acknowledged: false, edited: null } },
    ]);
    expect(screen.queryByText("systemctl restart unbound")).toBeNull();
  });

  it("a card shown again with a new nonce starts unticked", async () => {
    const fake = createFakeAi();
    render(<Stack api={fake} />);
    await act(async () => {});
    act(() => fake.emitApproval(open({ strong: true, risk: "R2" })));
    fireEvent.click(screen.getByRole("checkbox"));
    act(() => fake.emitApproval(open({ strong: true, risk: "R2", nonce: "n-2" })));
    expect((screen.getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
    expect(screen.getAllByRole("group")).toHaveLength(1);
  });

  it("names the target by the tab of its connection", async () => {
    const fake = createFakeAi();
    render(<Stack api={fake} connectionName={(id) => (id === "c1" ? "thor-dev · COM5" : null)} />);
    await act(async () => {});
    act(() => fake.emitApproval(open()));
    expect(screen.getByText(/thor-dev · COM5/)).toBeTruthy();
  });
});
