import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { createConversationStore, MAX_OPEN_CHATS } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";

// The production panel has a store and is bound to the connection of the selected tab
// (ADR-0062). Maintainer 2026-12-08: with no turn running, neither the header "+" nor the
// "x" of the conversation tag did anything. These tests drive that exact configuration
// through the store, with the tab row of DESIGN.md 3.6.2 (prototype figure 5).

const KEY = "ssh:n1100";

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({
  kind: "assistant",
  itemId,
  text,
  interrupted: false,
});

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mountOnTab(items: Item[] = [user(1, "ping"), assistant(2, "pong")]) {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "c1", seq: 1, items }), KEY);
  render(
    <AiPanel
      api={api}
      store={createConversationStore(api)}
      convKey={KEY}
      connectionName={() => "n1100-com"}
      device="n1100"
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
    />,
  );
  await screen.findByRole("textbox");
  if (items.length > 0) {
    await screen.findAllByText("pong");
  }
  return api;
}

const header = () =>
  within(document.querySelector(".srx-ai__head") as HTMLElement).getByRole("button", { name: "New chat" });
const tabRow = () => document.querySelector(".srx-ai__tabs") as HTMLElement;

// The backend attaches a new chat to the tab's current chat, which is empty; the fake API
// keys snapshots by connection, so the test seeds that empty chat before the click.
function seedEmptyNextChat(api: ReturnType<typeof createFakeAi>) {
  api.setSnapshot(blankSnapshot({ conversation: "c2", seq: 1, items: [] }), KEY);
}

describe("the panel bound to a terminal tab: the chat tabs", () => {
  it("shows the tab row with its own + and x even with one chat", async () => {
    await mountOnTab();

    const row = within(tabRow());
    expect(row.getAllByRole("tab")).toHaveLength(1);
    expect(row.getByRole("button", { name: "New chat" })).toBeTruthy();
    expect(row.getByRole("button", { name: "Close chat" })).toBeTruthy();
  });

  it("the header + opens a second chat tab and shows it empty", async () => {
    const api = await mountOnTab();
    seedEmptyNextChat(api);

    fireEvent.click(header());

    await waitFor(() => expect(api.calls).toContain("openChat"));
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));
    await waitFor(() => expect(screen.queryAllByText("pong")).toEqual([]));
  });

  it("the + at the end of the tab row does the same", async () => {
    const api = await mountOnTab();

    fireEvent.click(within(tabRow()).getByRole("button", { name: "New chat" }));

    await waitFor(() => expect(api.calls).toContain("openChat"));
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));
  });

  it("clicking + again while the new chat is still empty does not open a third", async () => {
    const api = await mountOnTab();
    seedEmptyNextChat(api);
    fireEvent.click(header());
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));
    await waitFor(() => expect(screen.queryAllByText("pong")).toEqual([]));

    fireEvent.click(header());

    expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2);
    expect(api.calls.filter((c) => c === "openChat")).toHaveLength(1);
  });

  // Maintainer 2026-12-10: on an empty chat the "+" did nothing at all, because the empty chat
  // already is the new chat. The click now answers by putting the cursor in the input.
  it.each([
    ["the + of the tab row", () => within(tabRow()).getByRole("button", { name: "New chat" })],
    ["the header +", header],
  ])("%s on an empty chat moves the cursor to the input", async (_name, button) => {
    await mountOnTab([]);
    const input = screen.getByRole("textbox");
    (document.activeElement as HTMLElement | null)?.blur();
    expect(document.activeElement).not.toBe(input);

    fireEvent.click(button());

    await waitFor(() => expect(document.activeElement).toBe(input));
    expect(within(tabRow()).getAllByRole("tab")).toHaveLength(1);
  });

  it("the x of the only tab clears the chat and keeps the tab", async () => {
    const api = await mountOnTab();

    fireEvent.click(within(tabRow()).getByRole("button", { name: "Close chat" }));

    await waitFor(() => expect(api.calls).toContain("new"));
    await act(async () => {
      api.emit({ type: "reset" }, KEY);
    });
    expect(screen.queryAllByText("pong")).toEqual([]);
    expect(within(tabRow()).getAllByRole("tab")).toHaveLength(1);
  });

  it("each tab closes by its own x and the other tab stays", async () => {
    const api = await mountOnTab();
    fireEvent.click(header());
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));

    const second = within(tabRow()).getAllByRole("tab")[1] as HTMLElement;
    fireEvent.click(within(second).getByRole("button", { name: "Close chat" }));

    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(1));
    expect(api.calls.some((c) => c.startsWith("closeChat:"))).toBe(true);
    expect(screen.getAllByText("pong").length).toBeGreaterThan(0);
  });

  // Maintainer 2026-12-17: history chat open, "+" made a new chat, then the history tab neither
  // switched nor closed.
  it("after + the first (history) tab switches back and closes by its own x", async () => {
    const api = await mountOnTab();
    seedEmptyNextChat(api);
    fireEvent.click(header());
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));

    const first = within(tabRow()).getAllByRole("tab")[0] as HTMLElement;
    fireEvent.click(first);
    await waitFor(() => expect(api.calls).toContain("setChat:0"));
    await waitFor(() => expect(first.getAttribute("aria-selected")).toBe("true"));

    fireEvent.click(within(first).getByRole("button", { name: "Close chat" }));
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(1));
    expect(api.calls).toContain("closeChat:0");
  });

  it("the x of a tab that is not current closes it at once", async () => {
    const api = await mountOnTab();
    seedEmptyNextChat(api);
    fireEvent.click(header());
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(2));

    const first = within(tabRow()).getAllByRole("tab")[0] as HTMLElement;
    fireEvent.click(within(first).getByRole("button", { name: "Close chat" }));

    await waitFor(() => expect(api.calls).toContain("closeChat:0"));
    await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(1));
  });

  it("at the limit the + is greyed and does nothing", async () => {
    const api = await mountOnTab();
    for (let n = 1; n < MAX_OPEN_CHATS; n += 1) {
      fireEvent.click(header());
      await waitFor(() => expect(within(tabRow()).getAllByRole("tab")).toHaveLength(n + 1));
      await act(async () => {
        api.setSnapshot(blankSnapshot({ conversation: `c${n + 1}`, seq: 1, items: [user(1, `m${n}`)] }), `${KEY}\u0000${n}`);
        api.emit({ type: "item_completed", item: user(1, `m${n}`) }, `${KEY}\u0000${n}`);
      });
    }

    const plus = within(tabRow()).getByRole("button", { name: "New chat" }) as HTMLButtonElement;
    expect(plus.disabled).toBe(true);
    expect((header() as HTMLButtonElement).disabled).toBe(true);
    const before = api.calls.length;
    fireEvent.click(plus);
    expect(api.calls.length).toBe(before);
  });
});

describe("the general conversation", () => {
  it("has no tab row and its + still starts over", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "g", seq: 1, items: [user(1, "hello"), assistant(2, "world")] }), null);
    render(
      <AiPanel
        api={api}
        store={createConversationStore(api)}
        convKey={null}
        device={null}
        connectionOpen={false}
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await screen.findAllByText("world");

    expect(within(tabRow()).queryAllByRole("tab")).toHaveLength(0);
    expect(within(tabRow()).queryByRole("button", { name: "New chat" })).toBeNull();
    fireEvent.click(header());
    await waitFor(() => expect(api.calls).toContain("new"));
    expect(api.calls).not.toContain("openChat");
  });
});
