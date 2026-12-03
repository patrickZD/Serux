import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi } from "./fakeApi";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const q = (id: number, text: string) => ({ id, text, refs: [] });

async function mountRunning() {
  const api = createFakeAi(blankSnapshot({ phase: "streaming", seq: 1 }));
  api.setOptions([{ id: "lab", name: "Lab", model: "m", protocol: "openai", analysisOnly: false }]);
  render(
    <AiPanel api={api} device={null} connectionOpen={false} endpointsVersion={0} collapsed={false}
      onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  return api;
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;

// DESIGN.md 4.9.17 (d), AC-222. A figure for this does not exist: the list sits above the box.
describe("the box while a turn runs", () => {
  it("keeps Stop and also offers Send, which queues the typed message", async () => {
    const api = await mountRunning();
    expect(screen.getByRole("button", { name: "Stop" })).toBeTruthy();
    fireEvent.change(box(), { target: { value: "also check the clock" } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
    await waitFor(() => expect(api.enqueued).toEqual([{ key: null, text: "also check the clock" }]));
    expect(box().value).toBe("");
  });

  it("queues on Enter too", async () => {
    const api = await mountRunning();
    fireEvent.change(box(), { target: { value: "and this" } });
    fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(api.enqueued.map((e) => e.text)).toEqual(["and this"]));
  });

  it("lists the waiting messages above the box and takes one back", async () => {
    const api = await mountRunning();
    act(() => api.emit({ type: "queue_changed", queued: [q(1, "first wait"), q(2, "second wait")], returned: [] }));
    const list = await screen.findByRole("list", { name: "Waiting to be sent" });
    expect(list.textContent).toContain("first wait");
    expect(list.textContent).toContain("second wait");
    fireEvent.click(screen.getAllByRole("button", { name: "Take back" })[1]!);
    await waitFor(() => expect(api.calls).toContain("unqueue:2"));
  });

  it("shows nothing when the queue is empty", async () => {
    await mountRunning();
    expect(screen.queryByRole("list", { name: "Waiting to be sent" })).toBeNull();
  });

  it("shows the waiting text as plain text, never as markup (RL-15)", async () => {
    const api = await mountRunning();
    act(() => api.emit({ type: "queue_changed", queued: [q(1, "<img src=x onerror=alert(1)>")], returned: [] }));
    const list = await screen.findByRole("list", { name: "Waiting to be sent" });
    expect(list.querySelector("img")).toBeNull();
    expect(list.textContent).toContain("<img src=x");
  });
});
