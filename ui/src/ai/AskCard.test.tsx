import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item, WebAsk } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";
import { questionOutcome } from "./question";

// DESIGN.md 3.6.3, AC-204, mockup figure 5: ask_user is a card while the turn
// waits, and one row once it is answered. Questions and options are text (RL-15).

type Tool = Extract<Item, { kind: "tool_call" }>;

const PORT = "<img src=x onerror=alert(1)>";
const USER = "<b>root</b>";

const QUESTIONS = [
  { question: "Which port?", kind: "single" as const, options: ["eth0", "enp2s0f0", PORT] },
  { question: `Which logs? ${USER}`, kind: "multi" as const, options: ["dmesg", "journal"] },
  { question: "Default user?", kind: "text" as const, options: [] as string[] },
];

function askOf(): WebAsk {
  return { kind: "questions", subject: "", questions: QUESTIONS } as unknown as WebAsk;
}

const waiting = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 3,
  callId: "call-3",
  name: "ask_user",
  input: JSON.stringify({ questions: QUESTIONS }),
  state: "asking",
  summary: "",
  ask: askOf(),
  ...over,
});

const answered = (result: string, over: Partial<Tool> = {}): Tool =>
  waiting({ state: "done", summary: "已回答", ask: undefined, result, ...over });

function chat(items: Item[], live = true, model: string | null = "qwen2.5-32b"): ChatState {
  return {
    ...emptyChat(),
    items,
    phase: live ? "running_tools" : "idle",
    meta: { 3: { at: 0, model } },
  };
}

function show(
  state: ChatState,
  onAnswer: (id: string, reply: { action: string }) => Promise<boolean> = async () => true,
) {
  render(<MessageList chat={state} onRetry={() => undefined} onAnswerQuestion={onAnswer} connectionName={() => null} />);
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("the question card while the turn waits", () => {
  it("names the model, numbers the questions, and offers skip and submit", () => {
    show(chat([waiting()]));

    const card = screen.getByRole("group", { name: "Question" });
    expect(card.textContent).toContain("qwen2.5-32b");
    expect(card.textContent).toContain("1. Which port?");
    expect(card.textContent).toContain("2. Which logs?");
    expect(card.textContent).toContain("3. Default user?");
    expect(screen.getByRole("button", { name: "Skip" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Submit" })).toBeTruthy();
  });

  it("after a switch, names both models and can ask again or open the picker", () => {
    const onAnswer = vi.fn(async () => true);
    const onChangeModel = vi.fn();
    render(
      <MessageList
        chat={chat([waiting()])}
        onRetry={() => undefined}
        onAnswerQuestion={onAnswer}
        nextModel="claude-opus-5-5"
        onChangeModel={onChangeModel}
        connectionName={() => null}
      />,
    );

    expect(screen.getByText("Asked by qwen2.5-32b · you just switched to claude-opus-5-5")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Switch model" }));
    fireEvent.click(screen.getByRole("button", { name: "Let claude-opus-5-5 ask again" }));

    expect(onChangeModel).toHaveBeenCalledTimes(1);
    expect(onAnswer).toHaveBeenCalledWith("call-3", { action: "supersede" });
  });

  it("shows the title alone when this window has no model name", () => {
    show(chat([waiting()], true, null));

    expect(screen.getByRole("group", { name: "Question" }).textContent).not.toContain("·");
  });

  it("draws questions and options as text, never as markup, and has no password box (RL-15)", () => {
    show(chat([waiting()]));

    expect(document.querySelector("img, b, script")).toBeNull();
    expect(document.body.textContent).toContain(PORT);
    expect(document.body.textContent).toContain(USER);
    expect(document.querySelector("input[type='password']")).toBeNull();
    expect((screen.getByRole("textbox", { name: "Default user?" }) as HTMLInputElement).type).toBe("text");
  });

  it("submits one answer per question, in order, and only once", async () => {
    const onAnswer = vi.fn(async () => true);
    show(chat([waiting()]), onAnswer);

    fireEvent.click(screen.getByRole("button", { name: "eth0" }));
    fireEvent.click(screen.getByRole("button", { name: "dmesg" }));
    fireEvent.click(screen.getByRole("button", { name: "journal" }));
    fireEvent.change(screen.getByRole("textbox"), { target: { value: USER } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    expect(onAnswer).toHaveBeenCalledTimes(1);
    expect(onAnswer).toHaveBeenCalledWith("call-3", {
      action: "submit",
      answers: [
        { choices: [0], text: "" },
        { choices: [0, 1], text: "" },
        { choices: [], text: USER },
      ],
    });
  });

  it("sends skip without the answers", async () => {
    const onAnswer = vi.fn(async () => true);
    show(chat([waiting()]), onAnswer);

    fireEvent.click(screen.getByRole("button", { name: "eth0" }));
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));

    expect(onAnswer).toHaveBeenCalledExactlyOnceWith("call-3", { action: "skip" });
  });

  it("keeps the card open and says the record was not written when the answer is refused", async () => {
    const onAnswer = vi.fn(async () => false);
    show(chat([waiting()]), onAnswer);

    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Skip" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Skip" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("moves a single choice with the arrow keys and submits the text field with Enter", () => {
    const onAnswer = vi.fn(async () => true);
    show(chat([waiting()]), onAnswer);

    const eth0 = screen.getByRole("button", { name: "eth0" });
    fireEvent.keyDown(eth0, { key: "ArrowRight" });
    expect((screen.getByRole("button", { name: "enp2s0f0" }) as HTMLButtonElement).getAttribute("aria-pressed")).toBe("true");

    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(onAnswer).toHaveBeenCalledTimes(1);
  });

  it("does not draw the card when the turn is not live", () => {
    show(chat([waiting()], false));

    expect(screen.queryByRole("group", { name: "Question" })).toBeNull();
  });
});

describe("the row after the answer", () => {
  it("is one row that says how many questions were answered", () => {
    const result = "状态：answered\n用户已回答。\n第 1 题：eth0\n第 2 题：未回答\n第 3 题：root";
    show(chat([answered(result)], false));

    const row = document.querySelector(".srx-ai__stp") as HTMLElement;
    expect(row.querySelector(".srx-ai__stp-lb")?.textContent).toBe("Question");
    expect(row.querySelector(".srx-ai__stp-mt")?.textContent).toBe("Answered 2");
    expect(screen.queryByRole("button", { name: "Submit" })).toBeNull();
  });

  it("says the card was skipped", () => {
    show(chat([answered("状态：skipped\n用户跳过了这些问题，没有回答。请按现有信息继续，或说明还缺什么。", { summary: "已跳过" })], false));

    expect(document.querySelector(".srx-ai__stp-mt")?.textContent).toBe("Skipped");
  });
});

describe("reading how a card ended", () => {
  it("counts the questions that have an answer", () => {
    expect(
      questionOutcome("状态：answered\n用户已回答。\n第 1 题：eth0\n第 2 题：未回答"),
    ).toEqual({ state: "answered", answered: 1 });
  });

  it("has no count for a skip, a stop, or a model switch", () => {
    expect(questionOutcome("状态：skipped\n用户跳过了这些问题，没有回答。请按现有信息继续，或说明还缺什么。")).toEqual({
      state: "skipped",
      answered: 0,
    });
    expect(questionOutcome("状态：stopped\n用户停止了本轮，问题没有回答。")).toEqual({ state: "stopped", answered: 0 });
    expect(questionOutcome("状态：superseded\n用户换了模型，请重新提出问题。")).toEqual({ state: "superseded", answered: 0 });
  });

  it("gives nothing for a result it does not know", () => {
    expect(questionOutcome(undefined)).toBeNull();
    expect(questionOutcome("状态：done\n用户回复：x")).toBeNull();
  });
});
