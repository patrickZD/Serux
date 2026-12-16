import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useMemo } from "react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { SessionView } from "../shell/api";
import { TabBar } from "../shell/TabBar";
import { AiPanel } from "./AiPanel";
import type { ConvKey, Item } from "./api";
import type { OpenCard } from "./approval";
import { createConversationStore, tabMarks, type ConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import type { ReferenceCard } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const user = (itemId: number, text: string): Item => ({ kind: "user", itemId, text, refs: [] });
const assistant = (itemId: number, text: string): Item => ({ kind: "assistant", itemId, text, interrupted: false });

const approval = (key: string | null, actionId: string): OpenCard => ({
  key,
  actionId,
  nonce: `n-${actionId}`,
  callId: `call-${actionId}`,
  connection: key ?? "com:x",
  channel: "serial",
  risk: "R1",
  strong: false,
  command: `cmd ${actionId}`,
  purpose: "p",
  expectedEffect: "e",
  rollback: null,
  dirty: false,
  canRemember: true,
  chat: null,
});

const card: ReferenceCard = {
  id: "k1",
  deviceName: "Thor",
  connection: "com:a",
  fromLine: 10,
  count: 2,
  fromTime: "2026-11-30T10:00:01.000+08:00",
  toTime: "2026-11-30T10:00:02.000+08:00",
  bytes: 20,
  lines: ["first", "second"],
  firstRow: "first",
};

function Panel({
  api,
  store,
  convKey,
  connectionName,
}: {
  api: FakeAi;
  store?: ConversationStore;
  convKey?: ConvKey;
  connectionName?: (id: string) => string | null;
}) {
  return (
    <AiPanel
      api={api}
      store={store}
      convKey={convKey}
      connectionName={connectionName}
      device="thor"
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => undefined}
      onOpenSettings={() => undefined}
    />
  );
}

/** A panel over the window's store, showing tab A; tab B has a conversation of its own. */
async function twoTabs() {
  const api = createFakeAi();
  api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "question in A")] }), "A");
  api.setSnapshot(blankSnapshot({ conversation: "cb", seq: 1, items: [user(1, "question in B")] }), "B");
  const store = createConversationStore(api);
  const view = render(<Panel api={api} store={store} convKey="A" />);
  await screen.findAllByText("question in A");
  const show = async (key: ConvKey, text: string) => {
    view.rerender(<Panel api={api} store={store} convKey={key} />);
    await screen.findAllByText(text);
  };
  return { api, store, show };
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const cards = () => screen.queryByRole("list", { name: "Quoted terminal text" });

// ADR-0062 B4, DESIGN.md 3.6 "窗口里的行为".
describe("the AI panel draws the conversation of the selected tab", () => {
  it("shows B's conversation after a switch, and A's again with its draft and cards", async () => {
    const { store, show } = await twoTabs();
    fireEvent.change(box(), { target: { value: "draft in A" } });
    act(() => store.patch("A", { references: [card] }));
    expect(cards()).not.toBeNull();

    await show("B", "question in B");
    expect(screen.queryAllByText("question in A")).toEqual([]);
    expect(box().value).toBe("");
    expect(cards()).toBeNull();

    await show("A", "question in A");
    expect(box().value).toBe("draft in A");
    expect(cards()).not.toBeNull();
  });

  it("keeps a turn of A running while B is shown, and shows what it said on the way back", async () => {
    const { api, show } = await twoTabs();
    await show("B", "question in B");

    act(() => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "lab", model: "m" }, "A");
      api.emit({ type: "item_completed", item: assistant(2, "answer while hidden") }, "A");
    });
    await show("A", "answer while hidden");

    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    expect(api.attachedKeys).toEqual(["A", "B"]);
    expect(api.detaches).toBe(0);
  });

  it("sends with the key of the tab shown", async () => {
    const { api, show } = await twoTabs();
    await show("B", "question in B");

    fireEvent.change(box(), { target: { value: "for B" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(api.sentKeys).toEqual(["B"]));
  });

  it("stops only the tab shown", async () => {
    const { api, show } = await twoTabs();
    act(() => api.emit({ type: "turn_started", turn: 1, endpoint: "lab", model: "m" }, "A"));
    await show("B", "question in B");
    act(() => api.emit({ type: "turn_started", turn: 1, endpoint: "lab", model: "m" }, "B"));

    fireEvent.click(await screen.findByRole("button", { name: "Stop" }));

    await waitFor(() => expect(api.keyedCalls).toEqual([{ key: "B", call: "stop" }]));
    await show("A", "question in A");
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
  });

  it("does not empty cards owned above when the tab changes, only when its conversation is replaced", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "question in A")] }), "A");
    api.setSnapshot(blankSnapshot({ conversation: "cb", seq: 1, items: [user(1, "question in B")] }), "B");
    const store = createConversationStore(api);
    let owned: ReferenceCard[] = [card];
    const panel = (key: ConvKey) => (
      <AiPanel
        api={api}
        store={store}
        convKey={key}
        device="thor"
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => undefined}
        onOpenSettings={() => undefined}
        references={owned}
        onReferencesChange={(next) => {
          owned = next;
        }}
      />
    );
    const view = render(panel("A"));
    await screen.findAllByText("question in A");

    view.rerender(panel("B"));
    await screen.findAllByText("question in B");
    expect(owned).toEqual([card]);

    await act(async () => {
      api.emit({ type: "conversation_changed", id: "cb2" }, "B");
      await Promise.resolve();
    });
    expect(owned).toEqual([]);
  });

  it("shows an approval card of tab A in A only, and answers it with A's key", async () => {
    const { api, show } = await twoTabs();
    act(() => api.emitApproval({ kind: "open", ...approval("A", "a1") }));
    expect(screen.getByText("cmd a1")).toBeTruthy();

    await show("B", "question in B");
    expect(screen.queryByText("cmd a1")).toBeNull();

    await show("A", "question in A");
    fireEvent.click(screen.getByRole("button", { name: "Approve" }));
    expect(api.approvalAnswers).toEqual([
      { key: "A", actionId: "a1", answer: { kind: "approve", nonce: "n-a1", acknowledged: false, edited: null } },
    ]);
    expect(screen.queryByText("cmd a1")).toBeNull();
  });

  it("shows the cards of a tab again after the window reloads", async () => {
    const api = createFakeAi();
    api.emitApproval({ kind: "open", ...approval("A", "a1") });

    render(<Panel api={api} store={createConversationStore(api)} convKey="A" />);

    expect(await screen.findByText("cmd a1")).toBeTruthy();
  });

  it("without a store draws the general conversation only", async () => {
    const api = createFakeAi(blankSnapshot({ items: [user(1, "general")] }));
    render(<Panel api={api} />);

    await screen.findAllByText("general");
    expect(api.attachedKeys).toEqual([null]);
  });
});

const tabOf = (connectionId: string, name: string, kind: SessionView["kind"]): SessionView => ({
  connectionId,
  deviceId: "n210",
  kind,
  name,
  status: "connected",
  reason: null,
  target: name,
});
const tabs = [tabOf("A", "n210-com", "serial"), tabOf("B", "n210-ssh", "ssh")];

/** The tab row and the sidebar over one store, as the window puts them together. */
function Window({ api, store, shown }: { api: FakeAi; store: ConversationStore; shown: ConvKey }) {
  const marks = useMemo(() => tabMarks(store), [store]);
  return (
    <>
      <TabBar
        tabs={tabs}
        selected={shown}
        aiMarks={marks}
        onSelect={() => undefined}
        onClose={() => undefined}
        onNew={() => undefined}
      />
      <Panel api={api} store={store} convKey={shown} />
    </>
  );
}

// ADR-0062 B7, DESIGN.md 3.6 "窗口里的行为": no turn stops on a card nobody can see.
describe("the dots on the terminal tabs", () => {
  it("marks tab A waiting while B is shown, clears it after the answer, and marks B's running turn", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "question in A")] }), "A");
    api.setSnapshot(blankSnapshot({ conversation: "cb", seq: 1, items: [user(1, "question in B")] }), "B");
    const store = createConversationStore(api);
    const view = render(<Window api={api} store={store} shown="A" />);
    await screen.findAllByText("question in A");
    view.rerender(<Window api={api} store={store} shown="B" />);
    await screen.findAllByText("question in B");
    const dot = (name: RegExp) => screen.getByRole("tab", { name }).querySelector(".srx-tab__ai");

    act(() => api.emitApproval({ kind: "open", ...approval("A", "a1") }));
    expect(dot(/n210-com/)?.getAttribute("data-state")).toBe("waiting");
    expect(dot(/n210-ssh/)).toBeNull();

    view.rerender(<Window api={api} store={store} shown="A" />);
    fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
    expect(dot(/n210-com/)).toBeNull();

    await act(async () => {
      api.emit({ type: "turn_started", turn: 2, endpoint: "lab", model: "m" }, "B");
      await Promise.resolve();
    });
    expect(dot(/n210-ssh/)?.getAttribute("data-state")).toBe("running");
  });
});

// DESIGN.md 3.6 "对话与终端标签的关联": the tag names the bound connection before the title.
describe("the chat tag of a conversation", () => {
  const tag = () => document.querySelector(".srx-ai__chat") as HTMLElement | null;
  const names = (id: string) => (id === "A" ? "n210-ssh" : null);

  it("puts the tab's connection name before the title, in the label and in the full title", async () => {
    const api = createFakeAi();
    api.setSnapshot(blankSnapshot({ conversation: "ca", seq: 1, items: [user(1, "gateway ping fails")] }), "A");

    render(<Panel api={api} store={createConversationStore(api)} convKey="A" connectionName={names} />);

    await screen.findAllByText("gateway ping fails");
    expect(tag()?.getAttribute("title")).toBe("n210-ssh · gateway ping fails");
    expect(tag()?.querySelector(".srx-ai__chattitle")?.textContent).toBe("n210-ssh · gateway ping fails");
  });

  it("calls the general conversation General", async () => {
    const api = createFakeAi(blankSnapshot({ items: [user(1, "what is ARP")] }));

    render(<Panel api={api} />);

    await screen.findAllByText("what is ARP");
    expect(tag()?.getAttribute("title")).toBe("General · what is ARP");
  });

  it("shows only the connection name for a tab's empty conversation, with nothing to close", async () => {
    const api = createFakeAi();

    render(<Panel api={api} store={createConversationStore(api)} convKey="A" connectionName={names} />);

    await waitFor(() => expect(tag()?.textContent).toBe("n210-ssh"));
    expect(tag()?.getAttribute("title")).toBe("n210-ssh");
    expect(screen.queryByRole("button", { name: "Close conversation" })).toBeNull();
  });
});
