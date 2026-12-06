import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { fromSnapshot } from "./chatState";
import { blankSnapshot } from "./fakeApi";
import { MessageList } from "./MessageList";
import type { Choice } from "./feedback";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const items: Item[] = [
  { kind: "user", itemId: 1, text: "why", refs: [] },
  { kind: "assistant", itemId: 2, text: "let me look", interrupted: false },
  { kind: "tool_call", itemId: 3, callId: "c1", name: "read_terminal", input: "{}", state: "done", summary: "" },
  { kind: "assistant", itemId: 4, text: "the cause is X", interrupted: false },
];

function list(ratings: Record<number, Choice>, onRate = vi.fn(async () => true), phase: "idle" | "streaming" = "idle") {
  const chat = fromSnapshot(blankSnapshot({ conversation: "c1", items, phase }));
  render(<MessageList chat={chat} onRetry={() => undefined} ratings={ratings} onRate={onRate} />);
  return onRate;
}

describe("feedback under the answers of a list (T160)", () => {
  it("only the final answer of a turn has the row, not the text between tool calls", () => {
    list({});

    expect(screen.getAllByRole("group", { name: "Answer feedback" })).toHaveLength(1);
    const row = screen.getByRole("group", { name: "Answer feedback" });
    expect(row.previousElementSibling?.textContent).toContain("the cause is X");
  });

  it("a click rates that answer by its item id", () => {
    const onRate = list({});

    fireEvent.click(screen.getByRole("button", { name: "Key step" }));

    expect(onRate).toHaveBeenCalledWith(4, expect.objectContaining({ keyStep: true }));
  });

  it("shows the last rating the backend holds when the conversation is opened again", () => {
    list({ 4: { state: "not_resolved", tags: ["inaccurate"], keyStep: false, note: "wrong driver" } });

    expect(screen.getByRole("button", { name: "Not resolved" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Inaccurate" }).getAttribute("aria-pressed")).toBe("true");
    expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("wrong driver");
  });

  it("has no row while the turn runs, since a call may still follow the text", () => {
    list({}, vi.fn(async () => true), "streaming");

    expect(screen.queryByRole("group", { name: "Answer feedback" })).toBeNull();
  });
});
