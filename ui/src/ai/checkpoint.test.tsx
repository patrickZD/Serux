import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { Item } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeCheckpoints, point } from "./fakeCheckpoint";
import { checkpointTip } from "./MessageList";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const items: Item[] = [
  { kind: "user", itemId: 1, text: "first question", refs: [] },
  { kind: "assistant", itemId: 2, text: "first answer", interrupted: false },
  { kind: "user", itemId: 3, text: "second question", refs: [] },
  { kind: "assistant", itemId: 4, text: "second answer", interrupted: false },
];

async function mount(phase: "idle" | "running_tools" = "idle") {
  const api = createFakeAi(blankSnapshot({ conversation: "c1", items, phase }));
  const checkpoints = createFakeCheckpoints();
  checkpoints.setList([point("cp-1"), point("cp-2")]);
  checkpoints.setImpact({ messages: 2, toolCalls: 1, deviceBytesSent: 12, pendingActions: 0 });
  render(
    <AiPanel
      api={api}
      checkpoints={checkpoints}
      device={null}
      connectionOpen={false}
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
    />,
  );
  await screen.findByText("second question");
  return { api, checkpoints };
}

/** What the backend's rewind sends: the window is reset, then the kept items come again. */
function rebuilt(api: FakeAi, kept: Item[]) {
  api.emit({ type: "reset" });
  for (const item of kept) {
    api.emit({ type: "item_completed", item });
  }
}

const dots = () => screen.findAllByRole("button", { name: "Roll back to here" });

describe("checkpoint: the rollback dot and question (T147, AC-182)", () => {
  it("shows a dot on each user message that has a checkpoint", async () => {
    await mount();
    expect(await dots()).toHaveLength(2);
  });

  // Figure 5 `.cp`: the dot carries "checkpoint · 10:04" and a ring on hover. Since e4f97ab every
  // item of a snapshot is stamped on first attach, so the tip always has a time.
  it("tells what the dot is in a tip of the app's own, not the engine's title", async () => {
    await mount();
    const [dot] = await dots();
    expect(dot?.hasAttribute("title")).toBe(false);
    const tip = dot?.querySelector(".srx-ai__cp-tip");
    expect(tip?.textContent).toMatch(/^checkpoint( · \d{2}:\d{2})?$/);
    expect(tip?.getAttribute("aria-hidden")).toBe("true");
  });

  it("puts the time of the message in the tip when this window saw it arrive", () => {
    expect(checkpointTip((k, o) => (k === "ai.rollback.tipAt" ? `cp · ${o?.time}` : "cp"), new Date(2026, 10, 16, 10, 4, 8).getTime())).toBe("cp · 10:04");
    expect(checkpointTip((k) => k, null)).toBe("ai.rollback.tip");
  });

  it("has no dot where the backend has no checkpoint", async () => {
    const api = createFakeAi(blankSnapshot({ conversation: "c1", items }));
    const checkpoints = createFakeCheckpoints();
    render(
      <AiPanel
        api={api}
        checkpoints={checkpoints}
        device={null}
        connectionOpen={false}
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await screen.findByText("second question");
    expect(screen.queryAllByRole("button", { name: "Roll back to here" })).toHaveLength(0);
  });

  it("says what comes after the point and that the device keeps what it ran", async () => {
    await mount();
    fireEvent.click((await dots())[1] as HTMLElement);
    const box = await screen.findByRole("dialog", { name: "Roll back to here" });
    expect(await within(box).findByText("2 message(s) after")).toBeTruthy();
    expect(within(box).getByText("1 tool call(s)")).toBeTruthy();
    expect(within(box).getByText("12 byte(s) sent to devices")).toBeTruthy();
    expect(within(box).getByText("0 action(s) waiting for approval")).toBeTruthy();
    expect(within(box).getByText("Commands already run on the device are not undone")).toBeTruthy();
  });

  it("Cancel and Esc close it without a rollback", async () => {
    const { checkpoints } = await mount();
    fireEvent.click((await dots())[1] as HTMLElement);
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click((await dots())[1] as HTMLElement);
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(checkpoints.rolledBack).toEqual([]);
  });

  it("rolls back, folds what came after as skipped, and unfolds it again", async () => {
    const { api, checkpoints } = await mount();
    checkpoints.onRollback(() => rebuilt(api, items.slice(0, 2)));
    fireEvent.click((await dots())[1] as HTMLElement);
    const box = await screen.findByRole("dialog");
    await within(box).findByText("2 message(s) after");
    fireEvent.click(within(box).getByRole("button", { name: "Roll back" }));

    const fold = await screen.findByRole("button", { name: "2 skipped" });
    expect(checkpoints.rolledBack).toEqual([["c1", "cp-2"]]);
    // The panel without a tab is the general conversation: every call names it (ADR-0062).
    expect(checkpoints.keys.every((k) => k === null)).toBe(true);
    expect(checkpoints.keys.length).toBeGreaterThan(0);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByText("second answer")).toBeNull();
    expect(fold.getAttribute("aria-expanded")).toBe("false");

    fireEvent.click(fold);
    expect(screen.getByText("second answer")).toBeTruthy();
    fireEvent.click(fold);
    expect(screen.queryByText("second answer")).toBeNull();
  });

  it("puts the message rolled back to in the box, to change and send again", async () => {
    const { api, checkpoints } = await mount();
    checkpoints.onRollback(() => rebuilt(api, items.slice(0, 2)));
    fireEvent.click((await dots())[1] as HTMLElement);
    await screen.findByText("2 message(s) after");
    fireEvent.click(screen.getByRole("button", { name: "Roll back" }));
    await screen.findByRole("button", { name: "2 skipped" });
    await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("second question"));
  });

  it("stops a running turn before it rolls back", async () => {
    const { api, checkpoints } = await mount("running_tools");
    checkpoints.onRollback(() => {
      // The backend refuses a running conversation; by now the stop must have gone out.
      expect(api.calls).toContain("stop");
      rebuilt(api, items.slice(0, 2));
    });
    fireEvent.click((await dots())[1] as HTMLElement);
    await screen.findByText("2 message(s) after");
    fireEvent.click(screen.getByRole("button", { name: "Roll back" }));
    await screen.findByRole("button", { name: "2 skipped" });
    expect(checkpoints.rolledBack).toHaveLength(1);
  });

  it("keeps the question open and says so when the rollback fails", async () => {
    const { checkpoints } = await mount();
    checkpoints.onRollback(() => {
      throw { kind: "busy" };
    });
    fireEvent.click((await dots())[1] as HTMLElement);
    await screen.findByText("2 message(s) after");
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Roll back" }));
    });
    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("The rollback did not work."));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /skipped/ })).toBeNull();
  });
});
