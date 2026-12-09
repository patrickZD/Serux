import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { createConversationStore } from "../ai/conversationStore";
import { initI18n } from "../i18n";
import { TimelinePanel } from "./TimelinePanel";

const invokeMock = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => undefined) }));

beforeAll(async () => {
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

// DESIGN.md 3.1.21: the title names the device and the conversation, and follows the chat shown.
function setup() {
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === "timeline_open") return Promise.resolve({ total: 0, connections: [], indexing: false });
    if (cmd === "timeline_page") {
      return Promise.resolve({ rows: [], matched: 0, total: 0, indexing: false, unreadable: 0 });
    }
    return Promise.resolve();
  });
  const api = createFakeAi();
  api.setSnapshot(
    blankSnapshot({
      conversation: "c1",
      seq: 1,
      items: [{ kind: "user", itemId: 1, text: "why is eth0 down", refs: [] }],
    }),
    "ssh:n1100",
  );
  const store = createConversationStore(api);
  store.ensure("ssh:n1100");
  return { api, store };
}

const lastRequest = () => {
  const calls = invokeMock.mock.calls.filter((c) => c[0] === "timeline_page");
  return (calls[calls.length - 1]?.[1] as { request: Record<string, unknown> }).request;
};

describe("TimelinePanel", () => {
  it("titles itself with the device and the first message, and asks for that conversation", async () => {
    const { store } = setup();
    render(
      <TimelinePanel store={store} connection="ssh:n1100" deviceName="N1100" sessionName="s" onClose={() => {}} />,
    );
    expect(await screen.findByRole("heading", { name: "N1100 · why is eth0 down" })).toBeTruthy();
    await waitFor(() =>
      expect(lastRequest()).toMatchObject({ connections: ["ssh:n1100"], conversation: "c1" }),
    );
  });

  it("follows the chat that is shown when the conversation changes", async () => {
    const { api, store } = setup();
    render(
      <TimelinePanel store={store} connection="ssh:n1100" deviceName="N1100" sessionName="s" onClose={() => {}} />,
    );
    await screen.findByRole("heading", { name: "N1100 · why is eth0 down" });
    // What the backend sends when the shown chat gives way to another conversation.
    await act(async () => {
      api.emit({ type: "reset" }, "ssh:n1100");
      api.emit({ type: "conversation_changed", id: "c2" }, "ssh:n1100");
      api.emit({ type: "item_completed", item: { kind: "user", itemId: 1, text: "reboot test", refs: [] } }, "ssh:n1100");
    });
    await waitFor(() => expect(lastRequest()).toMatchObject({ conversation: "c2" }));
    await waitFor(() => expect(screen.queryByRole("heading", { name: "N1100 · reboot test" })).toBeTruthy());
  });

  it("calls a conversation with no message yet New chat", async () => {
    const { store } = setup();
    render(
      <TimelinePanel store={store} connection="ssh:blank" deviceName="N1100" sessionName="s" onClose={() => {}} />,
    );
    expect(await screen.findByRole("heading", { name: "N1100 · New chat" })).toBeTruthy();
  });
});
