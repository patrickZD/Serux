import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";
import { userReplyOf } from "./userAction";

// DESIGN.md 4.9.2, AC-171, mockup figure 15: `request_user_action` is a card that
// says what to do and what to expect, and one row once it is answered.

type Tool = Extract<Item, { kind: "tool_call" }>;

const INSTRUCTION = "Power-cycle the Thor: unplug the supply for 5 s, then plug it in.";
const EXPECTED = "The port starts printing boot logs.";

const ask = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 3,
  callId: "call-3",
  name: "request_user_action",
  input: JSON.stringify({ instruction: INSTRUCTION, expected_observation: EXPECTED }),
  state: "asking",
  summary: "",
  ask: { kind: "user_action", subject: INSTRUCTION, detail: EXPECTED },
  ...over,
});

const answered = (over: Partial<Tool> = {}): Tool =>
  ask({
    state: "done",
    summary: "已完成",
    ask: undefined,
    result: "状态：done\n用户回复：The LED is on.",
    ...over,
  });

function chat(items: Item[], live = true): ChatState {
  return { ...emptyChat(), items, phase: live ? "streaming" : "idle" };
}

function show(
  state: ChatState,
  onAnswerUserAction: (id: string, done: boolean, text: string) => void = () => undefined,
) {
  render(
    <MessageList
      chat={state}
      onRetry={() => undefined}
      onAnswerUserAction={onAnswerUserAction}
      connectionName={() => null}
    />,
  );
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("the card while the turn waits", () => {
  it("says what to do and what to expect, with a box and two buttons", () => {
    show(chat([ask()]));

    const card = screen.getByRole("group", { name: "Action needed" });
    expect(card.textContent).toContain(INSTRUCTION);
    expect(card.textContent).toContain(`You should see · ${EXPECTED}`);
    expect(screen.getByRole("textbox", { name: "Add what you saw (optional)" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Done" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Can't do it" })).toBeTruthy();
  });

  it("has none of the web question's buttons and no filler text", () => {
    show(chat([ask()]));

    expect(screen.queryByRole("button", { name: "Allow" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Deny" })).toBeNull();
    // Nothing that only explains the wait (maintainer, 2026-11-27).
    expect(document.body.textContent).not.toMatch(/waiting|until you reply|Stop cancels/i);
  });

  it("sends Done with what was typed", () => {
    const onAnswer = vi.fn();
    show(chat([ask()]), onAnswer);

    fireEvent.change(screen.getByRole("textbox"), { target: { value: "The LED is on." } });
    fireEvent.click(screen.getByRole("button", { name: "Done" }));

    expect(onAnswer).toHaveBeenCalledExactlyOnceWith("call-3", true, "The LED is on.");
  });

  it("sends Can't do it, with or without text", () => {
    const onAnswer = vi.fn();
    show(chat([ask()]), onAnswer);

    fireEvent.click(screen.getByRole("button", { name: "Can't do it" }));

    expect(onAnswer).toHaveBeenCalledExactlyOnceWith("call-3", false, "");
  });

  it("turns the buttons and the box off after one answer, so a reply is sent once", () => {
    const onAnswer = vi.fn();
    show(chat([ask()]), onAnswer);

    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    fireEvent.click(screen.getByRole("button", { name: "Can't do it" }));

    expect(onAnswer).toHaveBeenCalledTimes(1);
    expect((screen.getByRole("textbox") as HTMLTextAreaElement | HTMLInputElement).disabled).toBe(true);
  });

  it("keeps the reply to a length the model is told about", () => {
    show(chat([ask()]));
    const box = screen.getByRole("textbox") as HTMLInputElement;
    expect(box.maxLength).toBe(2000);
  });

  it("does not draw the card when the turn is not live (the call was interrupted)", () => {
    show(chat([ask()], false));

    expect(screen.queryByRole("group", { name: "Action needed" })).toBeNull();
    expect(document.querySelector(".srx-ai__stp-mt")?.textContent).toBe("Interrupted");
  });
});

describe("the row after the answer", () => {
  it("is one row with the instruction and the figures, and the reply under it", () => {
    show(chat([answered()], false));

    const row = document.querySelector(".srx-ai__stp") as HTMLElement;
    expect(row.querySelector(".srx-ai__stp-lb")?.textContent).toBe(`Action needed · ${INSTRUCTION}`);
    expect(row.querySelector(".srx-ai__stp-mt")?.textContent).toBe("Done");
    expect(row.querySelector("svg[data-icon='userAction']")).not.toBeNull();
    expect(screen.getByText("Your reply").parentElement?.textContent).toContain("The LED is on.");
  });

  it("says it was not done when the person could not do it", () => {
    show(chat([answered({ summary: "无法完成", result: "状态：declined\n用户回复：（没有补充）" })], false));

    expect(document.querySelector(".srx-ai__stp-mt")?.textContent).toBe("Not done");
    expect(screen.queryByText("Your reply")).toBeNull();
  });

  it("shows the reply as text, never as markup (RL-15)", () => {
    show(chat([answered({ result: "状态：done\n用户回复：<img src=x onerror=alert(1)>" })], false));

    expect(document.querySelector("img")).toBeNull();
    expect(document.body.textContent).toContain("<img src=x onerror=alert(1)>");
  });
});

describe("reading the reply out of the result", () => {
  it("takes what follows the label, over lines", () => {
    expect(userReplyOf("状态：done\n用户回复：line one\nline two")).toEqual({ done: true, text: "line one\nline two" });
  });

  it("has no reply when the person added nothing", () => {
    expect(userReplyOf("状态：done\n用户回复：（没有补充）")).toEqual({ done: true, text: "" });
    expect(userReplyOf("状态：declined\n用户回复：（没有补充）")).toEqual({ done: false, text: "" });
  });

  it("gives nothing for a result it does not know", () => {
    expect(userReplyOf(undefined)).toBeNull();
    expect(userReplyOf("something else")).toBeNull();
  });
});
