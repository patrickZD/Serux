import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";

// Maintainer 2026-11-25: the streamed chat did not look like mockup figure 15. A
// turn is one block: the question, a thinking line, the steps, the answer. Only
// a new FAE question is set off by a line; the AI's own parts follow without one.

const css = readFileSync(resolve(dirname(fileURLToPath(import.meta.url)), "ai.css"), "utf8").replace(/\r\n/g, "\n");

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const thinking = (itemId: number, summary: string): Item => ({ kind: "reasoning", itemId, summary, interrupted: false });
const answer = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });
const step = (itemId: number): Item => ({
  kind: "tool_call",
  itemId,
  callId: `c${itemId}`,
  name: "web_fetch",
  input: '{"url":"https://docs.example.com/a"}',
  state: "done",
  summary: "1200 字符",
  result: "<web_page>x</web_page>",
});

function show(items: Item[]) {
  const chat: ChatState = { ...emptyChat(), items };
  render(<MessageList chat={chat} onRetry={() => undefined} />);
}

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

describe("one turn as figure 15 draws it", () => {
  it("draws a line only above a new FAE question, not between the AI's own parts", () => {
    // A rule that drew a line between any two messages put one under the
    // question, above every thinking line and above the answer.
    expect(css).not.toMatch(/\.srx-ai__msg \+ \.srx-ai__msg\s*\{/);
    expect(css).toMatch(/\* \+ \.srx-ai__msg--user\s*\{[^}]*border-top:\s*1px solid var\(--srx-line\)/);
  });

  it("puts the thinking line in no message block of its own, so nothing indents or lines it", () => {
    show([user(1, "why?"), thinking(2, "Look at the log first."), step(3), answer(4, "Because.")]);

    const think = document.querySelector(".srx-ai__think") as HTMLElement;
    expect(think.closest(".srx-ai__msg")).toBeNull();
  });

  it("says how long the thinking took and shows no text until it is opened", () => {
    show([user(1, "why?"), thinking(2, "The user wants this page.\nNext line.")]);
    const think = document.querySelector(".srx-ai__think") as HTMLElement;

    expect(think.textContent).toBe("Thought");
    expect(think.querySelector("svg[data-icon='stepChevron']")).not.toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Thought" }));

    expect(think.textContent).toContain("The user wants this page.");
  });
});

// Prove-It: a long conversation title squeezed the "Read only" badge onto two lines.
describe("the header", () => {
  it("keeps the mode badge on one line and at its own width, whatever the title", () => {
    const mode = css.match(/\.srx-ai__mode\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(mode).toMatch(/flex:\s*none/);
    expect(mode).toMatch(/white-space:\s*nowrap/);
  });
});

describe("the end of a turn", () => {
  it("draws the token count and time small and dim, set in like the messages", () => {
    const usage = css.match(/\.srx-ai__usage\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(usage).toMatch(/font-size:\s*11px/);
    expect(usage).toMatch(/padding-left:\s*14px/);
  });
});
