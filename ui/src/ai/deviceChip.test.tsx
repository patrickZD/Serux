import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { useState } from "react";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory, listItem, type FakeHistory } from "./fakeHistory";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const NAMES: Record<string, string> = { thor: "Thor A", nano: "Nano B" };

/** A panel whose tab device can be changed, as selecting another tab does. */
function Harness(props: { api: FakeAi; history: FakeHistory; start: string | null }) {
  const [device, setDevice] = useState<string | null>(props.start);
  return (
    <>
      <button onClick={() => setDevice("nano")}>to-nano</button>
      <button onClick={() => setDevice(null)}>to-none</button>
      <AiPanel
        api={props.api}
        history={props.history}
        device={device}
        deviceName={(id) => NAMES[id] ?? null}
        connectionOpen={false}
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />
    </>
  );
}

async function mount(start: string | null = "thor", items = [listItem({ id: "old", deviceIds: ["nano"] })]) {
  const api = createFakeAi(blankSnapshot());
  const history = createFakeHistory(items);
  render(<Harness api={api} history={history} start={start} />);
  await screen.findByRole("textbox");
  return { api, history };
}

const say = async (text: string) => {
  fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe(""));
};

describe("device tag of the conversation (T57 follow-up, DESIGN.md 3.6)", () => {
  it("names the device the next message is handled for", async () => {
    await mount();

    expect(screen.getByText("Next message: Thor A")).toBeTruthy();
  });

  it("says so when there is no device tab", async () => {
    await mount(null);

    expect(screen.getByText("Next message: no device")).toBeTruthy();
  });

  it("follows the selected tab", async () => {
    await mount();

    fireEvent.click(screen.getByText("to-nano"));

    expect(screen.getByText("Next message: Nano B")).toBeTruthy();
  });

  it("says nothing more while the conversation has only used the device of the tab", async () => {
    await mount();
    await say("first");

    expect(screen.queryByText(/This conversation also covered/)).toBeNull();
  });

  it("warns once the tab changes to a device the conversation did not cover, naming the earlier one", async () => {
    await mount();
    await say("first");

    fireEvent.click(screen.getByText("to-nano"));

    expect(screen.getByText("This conversation also covered: Thor A")).toBeTruthy();
    expect(screen.getByText("Next message: Nano B")).toBeTruthy();
  });

  it("does not count a message the backend refused", async () => {
    const { api } = await mount();
    api.failNext("busy");
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "first" } });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    await screen.findByText("The previous turn is still running.");

    fireEvent.click(screen.getByText("to-nano"));

    expect(screen.queryByText(/This conversation also covered/)).toBeNull();
  });

  it("forgets the earlier devices on a new conversation", async () => {
    await mount();
    await say("first");
    fireEvent.click(screen.getByText("to-nano"));
    expect(screen.getByText(/This conversation also covered/)).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "New chat" }));

    await waitFor(() => expect(screen.queryByText(/This conversation also covered/)).toBeNull());
  });

  it("learns the devices of a resumed conversation from its record", async () => {
    await mount("thor");
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    // The list starts on the current device; this conversation belongs to another one.
    fireEvent.click(await screen.findByRole("radio", { name: "All" }));
    fireEvent.click(await screen.findByText("old"));

    await screen.findByRole("textbox");
    await waitFor(() => expect(screen.getByText("This conversation also covered: Nano B")).toBeTruthy());
  });

  it("shows a device that no longer exists as a deleted one, not as an id", async () => {
    await mount("thor", [listItem({ id: "old", deviceIds: ["gone-1234"] })]);
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    // The list starts on the current device; this conversation belongs to another one.
    fireEvent.click(await screen.findByRole("radio", { name: "All" }));
    fireEvent.click(await screen.findByText("old"));

    expect(await screen.findByText("This conversation also covered: Deleted device")).toBeTruthy();
  });
});
