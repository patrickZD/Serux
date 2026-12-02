import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { Item } from "./api";
import { emptyChat, type ChatState } from "./chatState";
import { MessageList } from "./MessageList";

// The row of a loaded Skill (T163, AC-19, mockup figure 5 `skill-load`): "Loaded skill <name>",
// then version and source on the right. Both ways of loading make the same row.

const RESULT =
  '<skill name="uart-debug" version="0.2" source="personal" file="SKILL.md" untrusted="true">\nStep one.\n</skill>';

const load = (over: Partial<Extract<Item, { kind: "tool_call" }>> = {}): Item => ({
  kind: "tool_call",
  itemId: 2,
  callId: "c2",
  name: "load_skill",
  input: '{"name":"uart-debug"}',
  state: "done",
  summary: "uart-debug",
  result: RESULT,
  ...over,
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

describe("the row of a Skill the model loaded", () => {
  it("says which Skill, its version and where it is from", () => {
    show([load()]);
    const row = document.querySelector(".srx-ai__skill") as HTMLElement;
    expect(row.textContent).toContain("Loaded skill");
    expect(row.querySelector("b")?.textContent).toBe("uart-debug");
    expect(row.textContent).toContain("version v0.2");
    expect(row.querySelector(".srx-ai__skill-scope")?.textContent).toBe("personal");
  });

  it("leaves the version out when the Skill has none", () => {
    show([load({ result: '<skill name="a" source="builtin" file="SKILL.md" untrusted="true">\nx\n</skill>' })]);
    const row = document.querySelector(".srx-ai__skill") as HTMLElement;
    expect(row.textContent).not.toContain("version");
    expect(row.querySelector(".srx-ai__skill-scope")?.textContent).toBe("built-in");
  });

  it("is a step row, not a card with the file's text: the content is never drawn", () => {
    show([load()]);
    expect(screen.queryByText(/Step one/)).toBeNull();
  });

  it("shows the name while the call runs", () => {
    show([load({ state: "running", result: undefined })]);
    expect(screen.getByText("Loading skill")).toBeTruthy();
    expect(screen.getByText("uart-debug")).toBeTruthy();
  });

  it("says why when the Skill was not loaded", () => {
    show([load({ state: "failed", result: "错误：no_such_skill。没有这个 Skill。" })]);
    const row = document.querySelector(".srx-ai__skill") as HTMLElement;
    expect(row.textContent).toContain("Skill not loaded");
    expect(row.textContent).toContain("No such skill");
    expect(row.textContent).toContain("uart-debug");
  });

  it("draws a name or a reason from the file as plain text, never as markup", () => {
    show([
      load({
        result: '<skill name="x" version="&lt;img src=x&gt;" source="builtin" file="SKILL.md" untrusted="true">\nb\n</skill>',
      }),
    ]);
    expect(document.querySelector(".srx-ai__skill img")).toBeNull();
  });
});

describe("the row of a Skill the person chose with /<name>", () => {
  const notice: Item = { kind: "notice", itemId: 3, notice: "skill_loaded", text: "flash-check\t1.0.0\tbuiltin" };

  it("is the same row", () => {
    show([{ kind: "user", itemId: 1, text: "why", refs: [] }, notice]);
    const row = document.querySelector(".srx-ai__skill") as HTMLElement;
    expect(row.querySelector("b")?.textContent).toBe("flash-check");
    expect(row.textContent).toContain("version v1.0.0");
    expect(row.querySelector(".srx-ai__skill-scope")?.textContent).toBe("built-in");
  });

  it("draws no empty message bubble when the person typed only the Skill", () => {
    show([{ kind: "user", itemId: 1, text: "", refs: [] }, notice]);
    expect(document.querySelector(".srx-ai__msg--user")).toBeNull();
    expect(document.querySelector(".srx-ai__skill")).not.toBeNull();
  });

  it("shows nothing for a notice it cannot read", () => {
    show([{ kind: "notice", itemId: 3, notice: "skill_loaded", text: "garbage" }]);
    expect(document.querySelector(".srx-ai__skill")).toBeNull();
  });
});
