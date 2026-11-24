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

async function mount(start: string | null = "thor") {
  const api = createFakeAi(blankSnapshot());
  const history = createFakeHistory([listItem({ id: "old", deviceIds: ["nano"] })]);
  render(<Harness api={api} history={history} start={start} />);
  await screen.findByRole("textbox");
  return { api, history };
}

const say = async (text: string) => {
  fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
  await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe(""));
};

// DESIGN.md 3.6 "对话与设备的关联", 2026-11-24: the row above the box is gone; each
// message still goes with the device of the selected tab.
describe("the device of a message, without a device row (DESIGN.md 3.6)", () => {
  it("shows no device row above the box, with or without a device tab", async () => {
    await mount();
    expect(screen.queryByText(/Next message/)).toBeNull();
    expect(document.querySelector(".srx-ai__device")).toBeNull();

    fireEvent.click(screen.getByText("to-none"));

    expect(screen.queryByText(/Next message|no device/)).toBeNull();
  });

  it("names no earlier device after the tab changes", async () => {
    await mount();
    await say("first");

    fireEvent.click(screen.getByText("to-nano"));

    expect(screen.queryByText(/also covered/)).toBeNull();
    expect(screen.queryByText("Thor A")).toBeNull();
  });

  it("sends each message with the device of the tab selected at that moment", async () => {
    const { api } = await mount();
    await say("first");

    fireEvent.click(screen.getByText("to-nano"));
    await say("second");
    fireEvent.click(screen.getByText("to-none"));
    await say("third");

    expect(api.sentDevices).toEqual(["thor", "nano", null]);
  });

  it("resumes a conversation from the history and sends with the tab's device after it", async () => {
    const { api, history } = await mount("thor");
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    // The list starts on the current device; this conversation belongs to another one.
    fireEvent.click(await screen.findByRole("radio", { name: "All" }));
    fireEvent.click(await screen.findByText("old"));
    await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
    expect(history.resumed).toEqual([{ id: "old" }]);

    await say("after resume");

    expect(api.sentDevices).toEqual(["thor"]);
  });
});
