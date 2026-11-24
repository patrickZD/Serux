import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item, WebAnswer } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";

type Tool = Extract<Item, { kind: "tool_call" }>;

const search = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 7,
  callId: "call-7",
  name: "web_search",
  input: '{"query":"uboot env mmc fails"}',
  state: "done",
  summary: "2 条结果 · Brave",
  result:
    '<web_page source="search" provider="brave" untrusted="true">\n' +
    "1. Kernel docs\n   https://docs.kernel.org/admin\n   about oops\n" +
    "2. <b>Forum</b> thread\n   https://forum.example.test/t/9\n   snippet\n" +
    "</web_page>",
  ...over,
});

const fetchPage = (over: Partial<Tool> = {}): Tool => ({
  kind: "tool_call",
  itemId: 8,
  callId: "call-8",
  name: "web_fetch",
  input: '{"url":"https://docs.kernel.org/admin/guide.html"}',
  state: "done",
  summary: "1200 字符，已截断，省略 900 字节",
  result: '<web_page source="fetch" url="https://docs.kernel.org/admin/guide.html" untrusted="true">\ntitle: Guide\n</web_page>',
  ...over,
});

function chat(items: Item[]): ChatState {
  return { ...emptyChat(), items };
}

function show(items: Item[], onAnswerWeb: (id: string, a: WebAnswer) => void = () => undefined) {
  return render(<MessageList chat={chat(items)} onRetry={() => undefined} onAnswerWeb={onAnswerWeb} />);
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("WebToolCard: search", () => {
  it("shows the words searched for, the state, the service and how many results", () => {
    show([search()]);
    const card = document.querySelector(".srx-ai__tool") as HTMLElement;
    expect(card.textContent).toContain("uboot env mmc fails");
    expect(card.textContent).toContain("Done");
    expect(card.textContent).toContain("Brave");
    expect(card.textContent).toContain("Results: 2");
  });

  it("lists one line per result as site and title, and reads a title as text", () => {
    show([search()]);
    const lines = Array.from(document.querySelectorAll(".srx-ai__web-hits li")).map((li) => li.textContent);
    expect(lines).toEqual(["docs.kernel.org · Kernel docs", "forum.example.test · <b>Forum</b> thread"]);
    expect(document.querySelector(".srx-ai__web-hits b")).toBeNull();
  });

  it("does not show what was hidden before sending, or an address, in the title row", () => {
    show([search()]);
    const row = (document.querySelector(".srx-ai__tool-row") as HTMLElement).textContent ?? "";
    expect(row).not.toMatch(/REDACTED|PRIVATE_IP|https?:\/\//);
  });

  it("says there were no results when there were none", () => {
    show([search({ summary: "0 条结果 · Brave", result: '<web_page source="search" provider="brave" untrusted="true">\n没有结果。\n</web_page>' })]);
    expect(screen.getByText("No results")).toBeTruthy();
    expect(document.querySelector(".srx-ai__web-hits")).toBeNull();
  });

  it("shows a generic title while the words are still arriving", () => {
    show([search({ state: "generating", input: '{"quer', summary: "", result: undefined })]);
    expect(screen.getByText("Web search")).toBeTruthy();
  });

  it("opens to what went back to the model, as text", () => {
    show([search()]);
    fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(document.querySelector(".srx-ai__tool-body")?.textContent).toContain("<web_page");
    expect(document.querySelector(".srx-ai__tool-body b")).toBeNull();
  });
});

describe("WebToolCard: read", () => {
  it("shows the site and how much text came back, and that it was cut", () => {
    show([fetchPage()]);
    const card = document.querySelector(".srx-ai__tool") as HTMLElement;
    expect(card.textContent).toContain("docs.kernel.org");
    expect(card.textContent).not.toContain("/admin/guide.html");
    expect(card.textContent).toContain("Characters: 1200");
    expect(card.textContent).toContain("cut");
  });
});

describe("WebToolCard: asking", () => {
  const asking = (ask: Tool["ask"], over: Partial<Tool> = {}) =>
    fetchPage({ state: "asking", summary: "", result: undefined, ask, ...over });

  it("asks about the domain with three buttons and sends the matching answer", () => {
    const answers: Array<[string, WebAnswer]> = [];
    show([asking({ kind: "domain", subject: "elsewhere.example.test" })], (id, a) => answers.push([id, a]));
    expect(screen.getByRole("group", { name: "Read elsewhere.example.test?" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Allow" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Allow this domain" }));
    expect(answers).toEqual([["call-8", "allow_domain"]]);
  });

  it("has the once and deny answers too", () => {
    const answers: WebAnswer[] = [];
    show([asking({ kind: "domain", subject: "a.example.test" })], (_, a) => answers.push(a));
    fireEvent.click(screen.getByRole("button", { name: "Just this once" }));
    cleanup();
    show([asking({ kind: "domain", subject: "a.example.test" })], (_, a) => answers.push(a));
    fireEvent.click(screen.getByRole("button", { name: "Deny" }));
    expect(answers).toEqual(["allow_once", "deny"]);
  });

  it("asks the first-use question with two buttons and no query, address or notice text", () => {
    const answers: WebAnswer[] = [];
    show([search({ state: "asking", summary: "", result: undefined, ask: { kind: "first_use", subject: "Brave" } })], (_, a) =>
      answers.push(a),
    );
    const group = screen.getByRole("group", { name: "Use Brave to search the web?" });
    expect(group.textContent).toBe("Use Brave to search the web?AllowDeny");
    expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Allow", "Deny"]);
    fireEvent.click(screen.getByRole("button", { name: "Allow" }));
    expect(answers).toEqual(["allow"]);
  });

  it("turns the buttons off once one is pressed, so an answer is sent once", () => {
    const onAnswer = vi.fn();
    show([asking({ kind: "domain", subject: "a.example.test" })], onAnswer);
    fireEvent.click(screen.getByRole("button", { name: "Just this once" }));
    fireEvent.click(screen.getByRole("button", { name: "Just this once" }));
    fireEvent.click(screen.getByRole("button", { name: "Deny" }));
    expect(onAnswer).toHaveBeenCalledTimes(1);
    for (const name of ["Just this once", "Allow this domain", "Deny"]) {
      expect(screen.getByRole("button", { name })).toHaveProperty("disabled", true);
    }
  });

  it("says it is waiting for the person", () => {
    show([asking({ kind: "domain", subject: "a.example.test" })]);
    expect(document.querySelector(".srx-ai__tool-state")?.textContent).toBe("Waiting for you");
  });
});

describe("WebToolCard: failure", () => {
  it("says why in the language of the window, not the backend's fixed sentence", () => {
    show([
      fetchPage({
        state: "failed",
        summary: "本回合的联网次数已用完。请基于已读到的内容给出结论。",
        result: "本回合的联网次数已用完。请基于已读到的内容给出结论。",
      }),
    ]);
    expect(screen.getByRole("status").textContent).toBe("The limit for this turn is used up.");
    expect(document.body.textContent).not.toContain("联网次数");
  });

  it("falls back to a plain failure for a text it does not know", () => {
    show([fetchPage({ state: "failed", summary: "something else", result: "something else" })]);
    expect(screen.getByRole("status").textContent).toBe("Failed.");
  });
});
