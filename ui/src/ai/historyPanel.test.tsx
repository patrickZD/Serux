import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { createConversationStore } from "./conversationStore";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import { createFakeHistory, listItem } from "./fakeHistory";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount() {
  const api = createFakeAi(blankSnapshot({ conversation: "open-one" }));
  const history = createFakeHistory([listItem({ id: "old-one", title: "older chat" })]);
  render(
    <AiPanel
      api={api}
      history={history}
      device={null}
      connectionOpen={false}
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
    />,
  );
  await screen.findByRole("textbox");
  return { api, history };
}

describe("AiPanel: conversation history (T78)", () => {
  it("opens from the header, and Esc goes back to the conversation", async () => {
    await mount();
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    expect(await screen.findByText("older chat")).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(screen.getByRole("textbox")).toBeTruthy();
  });

  // Maintainer 2026-12-08: a hovered row and the keyboard-selected row were both lit and both
  // showed the delete icon. The pointer takes the selection, so one row is lit at a time.
  it("lights one row at a time: the pointer takes the selection from the first row", async () => {
    const api = createFakeAi(blankSnapshot({ conversation: "open-one" }));
    const history = createFakeHistory([
      listItem({ id: "old-one", title: "older chat" }),
      listItem({ id: "old-two", title: "other chat" }),
    ]);
    render(
      <AiPanel
        api={api}
        history={history}
        device={null}
        connectionOpen={false}
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await screen.findByRole("textbox");
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    const rows = await screen.findAllByRole("option");
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["true", "false"]);
    const second = rows[1];
    if (second === undefined) {
      throw new Error("the second history row is missing");
    }
    fireEvent.mouseEnter(second);
    expect(rows.map((r) => r.getAttribute("aria-selected"))).toEqual(["false", "true"]);
  });

  it("resumes a conversation and returns to the conversation area", async () => {
    const { history } = await mount();
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    fireEvent.click(await screen.findByText("older chat"));
    await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
    expect(history.resumed).toEqual([{ id: "old-one" }]);
  });

  it("resumes into the shown tab's conversation: the history gets that tab's key", async () => {
    const api = createFakeAi();
    const history = createFakeHistory([listItem({ id: "old-one", title: "older chat", deviceIds: ["n210"] })]);
    render(
      <AiPanel
        api={api}
        store={createConversationStore(api)}
        convKey="ssh:n210"
        history={history}
        device="n210"
        connectionOpen
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await screen.findByRole("textbox");

    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    fireEvent.click(await screen.findByText("older chat"));

    await waitFor(() => expect(history.resumedKeys).toEqual(["ssh:n210"]));
  });

  it("asks to stop first while a turn is running, and keeps the view open", async () => {
    const { api, history } = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    });
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    fireEvent.click(await screen.findByText("older chat"));
    expect(await screen.findByText("Stop the current turn first.")).toBeTruthy();
    expect(history.resumed).toEqual([]);
    expect(screen.getByRole("searchbox")).toBeTruthy();
  });

  it("refuses to delete the open conversation", async () => {
    const api = createFakeAi(blankSnapshot({ conversation: "old-one" }));
    const history = createFakeHistory([listItem({ id: "old-one", title: "older chat" })]);
    render(
      <AiPanel api={api} history={history} device={null} connectionOpen={false} endpointsVersion={0}
        collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
    );
    await screen.findByRole("textbox");
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    await screen.findByText("older chat");
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("This is the open conversation. Start a new one first.")).toBeTruthy();
    expect(history.removed).toEqual([]);
  });
});
