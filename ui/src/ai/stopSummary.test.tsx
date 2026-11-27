import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { createFakeAi, type FakeAi } from "./fakeApi";

// DESIGN.md 4.7.5, AC-169, T142: Stop, "Stop and interrupt" while a command runs,
// and the list of the turn's actions the panel shows afterwards.

const action = (state: "running" | "done" = "running"): Item => ({
  kind: "tool_call",
  itemId: 2,
  callId: "c1",
  name: "run_command",
  input: JSON.stringify({ connection: "ssh:lab", command: "uname -a" }),
  state,
  summary: "",
});

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

/** The Stop under the box; a running step row has a Stop of its own as well. */
const underTheBox = (): HTMLElement =>
  screen.getAllByRole("button", { name: "Stop" }).find((b) => b.classList.contains("srx-ai__act--stop")) as HTMLElement;

async function running(items: Item[]): Promise<FakeAi> {
  const api = createFakeAi();
  render(
    <AiPanel api={api} device="thor" connectionOpen endpointsVersion={0} collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  await act(async () => {
    api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    for (const item of items) {
      api.emit({ type: "item_started", item });
    }
  });
  return api;
}

describe("Stop and the list of the turn's actions", () => {
  it("Stop calls stop without an interrupt and shows what ran, what did not and what is unknown", async () => {
    const api = await running([action()]);
    api.setStopList([
      { group: "executed", command: "uname -a" },
      { group: "not_executed", command: "reboot" },
      { group: "unknown", command: "sleep 100" },
    ]);

    await act(async () => {
      fireEvent.click(underTheBox());
    });

    expect(api.calls).toContain("stop");
    const list = screen.getByRole("region", { name: "This turn's actions" });
    expect(within(list).getByText("Executed")).toBeTruthy();
    expect(within(list).getByText("Not executed")).toBeTruthy();
    expect(within(list).getByText("Result unknown")).toBeTruthy();
    expect(within(list).getByText("reboot")).toBeTruthy();
    expect(within(list).getByText("sleep 100")).toBeTruthy();
  });

  it("offers Stop and interrupt only while a command runs, and it asks for the interrupt", async () => {
    const api = await running([action()]);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Stop and interrupt" }));
    });
    expect(api.calls).toContain("stop:interrupt");
  });

  it("has no Stop and interrupt when nothing is running on a connection", async () => {
    await running([action("done")]);
    expect(screen.queryByRole("button", { name: "Stop and interrupt" })).toBeNull();
  });

  it("shows no list when the turn had no actions", async () => {
    const api = await running([action()]);
    api.setStopList([]);
    await act(async () => {
      fireEvent.click(underTheBox());
    });
    expect(screen.queryByRole("region", { name: "This turn's actions" })).toBeNull();
  });
});
