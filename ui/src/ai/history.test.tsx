import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { createFakeHistory, listItem, type FakeHistory } from "./fakeHistory";
import { HUE_COUNT, hueOf } from "./history";
import { HistoryView } from "./HistoryView";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const rows = () => screen.getAllByRole("option");

async function mount(
  api: FakeHistory,
  over: Partial<Parameters<typeof HistoryView>[0]> = {},
) {
  const onResumed = vi.fn();
  const onClose = vi.fn();
  render(
    <HistoryView
      api={api}
      device={null}
      deviceName={(id) => (id === "d1" ? "thor-dev" : null)}
      running={false}
      activeId={null}
      onResumed={onResumed}
      onClose={onClose}
      {...over}
    />,
  );
  await waitFor(() => expect(api.queries.length).toBeGreaterThan(0));
  return { onResumed, onClose };
}

describe("hueOf", () => {
  it("gives a device the same hue every time, inside the palette", () => {
    for (const id of ["thor", "orin-b", "n100", "n210", ""]) {
      expect(hueOf(id)).toBe(hueOf(id));
      expect(hueOf(id)).toBeGreaterThanOrEqual(0);
      expect(hueOf(id)).toBeLessThan(HUE_COUNT);
      expect(Number.isInteger(hueOf(id))).toBe(true);
    }
  });

  it("spreads many devices over the palette instead of using one hue", () => {
    const ids = Array.from({ length: 24 }, (_, i) => `device-${i}`);

    const used = new Set(ids.map(hueOf));

    expect(used.size).toBeGreaterThanOrEqual(4);
  });

  it("does not depend on letter case, so a renamed id spelling keeps its colour", () => {
    expect(hueOf("Thor")).toBe(hueOf("thor"));
  });
});

describe("history list (DESIGN.md 4.9.13, AC-96)", () => {
  it("lists a conversation with its title, first device, extra devices and model", async () => {
    const api = createFakeHistory([
      listItem({ id: "a", title: "eth0 keeps dropping", deviceIds: ["d1", "d2"], lastModel: "qwen2.5-32b" }),
    ]);
    await mount(api);
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;
    expect(within(row).getByText("eth0 keeps dropping")).toBeTruthy();
    expect(within(row).getByText("thor-dev +1")).toBeTruthy();
    expect(within(row).getByText("qwen2.5-32b")).toBeTruthy();
  });

  it("writes a title in the hue of its device: the same device always the same hue", async () => {
    const api = createFakeHistory([
      listItem({ id: "a", title: "first on d1", deviceIds: ["d1"] }),
      listItem({ id: "b", title: "second on d1", deviceIds: ["d1", "d2"] }),
      listItem({ id: "c", title: "no device", deviceIds: [] }),
    ]);
    await mount(api);
    const [a, b, c] = (await screen.findAllByRole("option")) as HTMLElement[];
    const hue = (row: HTMLElement | undefined) =>
      [...(row?.querySelector(".srx-hist__title")?.classList ?? [])].find((n) => n.startsWith("srx-hist__hue-"));

    expect(hue(a)).toMatch(/^srx-hist__hue-[0-5]$/);
    expect(hue(b)).toBe(hue(a));
    expect(hue(c)).toBeUndefined();
  });

  it("starts on the current device when there is one, and on all conversations otherwise", async () => {
    const withDevice = createFakeHistory([listItem({ id: "a", deviceIds: ["d1"] })]);
    await mount(withDevice, { device: "d1" });
    expect(withDevice.queries[0]?.device).toBe("d1");
    cleanup();

    const without = createFakeHistory([listItem({ id: "a" })]);
    await mount(without);
    expect(without.queries[0]?.device).toBeUndefined();
  });

  it("lists everything after the switch is moved to All", async () => {
    const api = createFakeHistory([listItem({ id: "a", deviceIds: ["d1"] }), listItem({ id: "b", deviceIds: ["d2"] })]);
    await mount(api, { device: "d1" });
    expect(await screen.findAllByRole("option")).toHaveLength(1);
    fireEvent.click(screen.getByRole("radio", { name: "All" }));
    await waitFor(() => expect(rows()).toHaveLength(2));
    expect(api.queries.at(-1)?.device).toBeUndefined();
  });

  it("shows the title as text: markup in it is not rendered (RL-15)", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "<img src=x onerror=alert(1)>" })]);
    await mount(api);
    await screen.findAllByRole("option");
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
    expect(document.querySelector("img")).toBeNull();
  });

  it("shows an untitled conversation with a local label", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "" })]);
    await mount(api);
    expect(await screen.findByText("Untitled")).toBeTruthy();
  });

  it("loads the next page on request and counts what is shown", async () => {
    const many = Array.from({ length: 3 }, (_, i) => listItem({ id: `c${i}`, title: `chat ${i}` }));
    const api = createFakeHistory(many);
    await mount(api, { pageSize: 2 });
    await waitFor(() => expect(rows()).toHaveLength(2));
    fireEvent.click(screen.getByRole("button", { name: "Load more" }));
    await waitFor(() => expect(rows()).toHaveLength(3));
    expect(api.queries.at(-1)?.cursor).toBe("2");
    expect(screen.getByText("Conversations shown: 3")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Load more" })).toBeNull();
  });
});

describe("history search", () => {
  it("waits 250 ms after the last key, and each request carries a newer id", async () => {
    vi.useFakeTimers();
    const api = createFakeHistory([listItem({ id: "a", title: "ethernet down" })]);
    render(
      <HistoryView api={api} device={null} running={false} activeId={null} onResumed={vi.fn()} onClose={vi.fn()} />,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(0);
    });
    const before = api.queries.length;
    const box = screen.getByRole("searchbox");
    fireEvent.change(box, { target: { value: "et" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(api.queries.length).toBe(before);
    fireEvent.change(box, { target: { value: "eth" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(249);
    });
    expect(api.queries.length).toBe(before);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(api.queries.length).toBe(before + 1);
    const last = api.queries.at(-1);
    expect(last?.query).toBe("eth");
    fireEvent.change(box, { target: { value: "ethe" } });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(250);
    });
    expect(api.queries.at(-1)?.requestId).toBeGreaterThan(last?.requestId ?? Number.MAX_SAFE_INTEGER);
  });

  it("shows the snippet of a hit as plain text", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "x", snippet: "…ping <b>lost</b>…" })]);
    await mount(api);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "x" } });
    expect(await screen.findByText("…ping <b>lost</b>…")).toBeTruthy();
    expect(document.querySelector("b")).toBeNull();
  });

  it("drops the reply of a search that a newer one replaced", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "alpha" })]);
    await mount(api);
    await screen.findAllByRole("option");
    api.cancelNext();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "al" } });
    await waitFor(() => expect(api.queries.at(-1)?.query).toBe("al"));
    // A cancelled reply is not a result: the list keeps what it had.
    expect(rows()).toHaveLength(1);
    expect(screen.queryByText(/No conversations/)).toBeNull();
  });

  it("says when only the latest conversations were searched", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "alpha" })]);
    await mount(api);
    api.partialNext();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "alpha" } });
    expect(await screen.findByText("Only the latest conversations were searched.")).toBeTruthy();
  });

  it("says so when nothing matches", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "alpha" })]);
    await mount(api);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "zzz" } });
    expect(await screen.findByText("No conversations match.")).toBeTruthy();
  });
});

describe("resume from the list", () => {
  it("moves with Up and Down and resumes the highlighted row on Enter", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "first" }), listItem({ id: "b", title: "second" })]);
    const { onResumed } = await mount(api);
    await screen.findAllByRole("option");
    const box = screen.getByRole("searchbox");
    expect(rows()[0]?.getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(box, { key: "ArrowDown" });
    expect(rows()[1]?.getAttribute("aria-selected")).toBe("true");
    expect(box.getAttribute("aria-activedescendant")).toBe(rows()[1]?.id);
    fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(onResumed).toHaveBeenCalled());
    expect(api.resumed).toEqual([{ id: "b" }]);
  });

  it("does not take Enter while an input method is composing", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    await mount(api);
    await screen.findAllByRole("option");
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Enter", isComposing: true });
    expect(api.resumed).toEqual([]);
  });

  it("asks to stop the running turn first and does not call the backend", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    await mount(api, { running: true });
    fireEvent.click((await screen.findAllByRole("option"))[0] as HTMLElement);
    expect(await screen.findByText("Stop the current turn first.")).toBeTruthy();
    expect(api.resumed).toEqual([]);
  });

  it("shows the backend's busy answer the same way", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    api.failResume({ kind: "busy" });
    const { onResumed } = await mount(api);
    fireEvent.click((await screen.findAllByRole("option"))[0] as HTMLElement);
    expect(await screen.findByText("Stop the current turn first.")).toBeTruthy();
    expect(onResumed).not.toHaveBeenCalled();
  });

  it("offers the configured endpoints when the old one is gone, then resumes with the choice", async () => {
    const api = createFakeHistory([listItem({ id: "a", lastEndpointId: "old" })]);
    api.setEndpoints([
      { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b" },
      { id: "cloud", name: "Cloud", model: "claude" },
    ]);
    api.failResume({ kind: "endpoint_missing", endpoint: "old" });
    const { onResumed } = await mount(api);
    fireEvent.click((await screen.findAllByRole("option"))[0] as HTMLElement);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: /Lab vLLM/ }));
    await waitFor(() => expect(onResumed).toHaveBeenCalled());
    expect(api.resumed).toEqual([{ id: "a" }, { id: "a", endpointId: "lab" }]);
  });

  it.each([
    [{ kind: "not_found" }, "This conversation no longer exists."],
    [{ kind: "unreadable" }, "This conversation cannot be read."],
    [{ kind: "not_portable" }, "This conversation used server-side compaction. Continue it with the same kind of endpoint."],
    [{ kind: "audit" }, "Cannot resume now. Try again later."],
  ] as const)("explains %j", async (failure, text) => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    api.failResume(failure);
    await mount(api);
    fireEvent.click((await screen.findAllByRole("option"))[0] as HTMLElement);
    expect(await screen.findByText(text)).toBeTruthy();
  });

  it("leaves an unreadable entry with delete only", async () => {
    const api = createFakeHistory([listItem({ id: "20260101-000000-abcd", title: "", unreadable: true })]);
    await mount(api);
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;
    expect(within(row).getByText("20260101-000000-abcd")).toBeTruthy();
    fireEvent.click(row);
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Enter" });
    expect(api.resumed).toEqual([]);
    expect(within(row).getByRole("button", { name: "Delete" })).toBeTruthy();
  });
});

describe("delete and clear", () => {
  it("deletes only after the confirmation", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "first" }), listItem({ id: "b", title: "second" })]);
    await mount(api);
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
    expect(api.removed).toEqual([]);
    const dialog = await screen.findByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(api.removed).toEqual([]);
    fireEvent.click(within((await screen.findAllByRole("option"))[0] as HTMLElement).getByRole("button", { name: "Delete" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(api.removed).toEqual(["a"]));
    await waitFor(() => expect(rows()).toHaveLength(1));
  });

  it("opens the confirmation on the Delete key and closes the dialog on Esc without leaving the view", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    const { onClose } = await mount(api);
    await screen.findAllByRole("option");
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Delete" });
    expect(await screen.findByRole("alertdialog")).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("alertdialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(onClose).not.toHaveBeenCalled();
    expect(api.removed).toEqual([]);
  });

  it("keeps the Delete key for editing while there is text in the search box", async () => {
    const api = createFakeHistory([listItem({ id: "a", title: "alpha" })]);
    await mount(api);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "alp" } });
    await screen.findAllByRole("option");
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Delete" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("says the open conversation cannot be deleted, without calling the backend", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    await mount(api, { activeId: "a" });
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("This is the open conversation. Start a new one first.")).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.removed).toEqual([]);
  });

  it("says the same when the backend refuses with in_use", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    api.failRemove({ kind: "in_use" });
    await mount(api);
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Delete" }));
    expect(await screen.findByText("This is the open conversation. Start a new one first.")).toBeTruthy();
  });

  it("clears the history after the confirmation and reports what could not be removed", async () => {
    const api = createFakeHistory([listItem({ id: "a" }), listItem({ id: "b" })]);
    api.setClearResult({ removed: 1, failed: ["20260101-000000-abcd"] });
    await mount(api);
    await screen.findAllByRole("option");
    fireEvent.click(screen.getByRole("button", { name: "Clear history" }));
    expect(api.cleared).toBe(0);
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Clear history" }));
    await waitFor(() => expect(api.cleared).toBe(1));
    expect(await screen.findByText("Could not remove: 1.")).toBeTruthy();
  });
});

describe("the confirmation dialogs", () => {
  it("sit on the page itself and not inside the history view, so nothing in the terminal paints over them", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    await mount(api);
    await screen.findAllByRole("option");

    fireEvent.click(screen.getByRole("button", { name: "Clear history" }));

    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.closest(".srx-hist")).toBeNull();
    expect(document.body.contains(dialog)).toBe(true);
  });

  it("tell what clearing removes: how many conversations and how much room, and that the open one stays", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    api.setUsage({ count: 12, bytes: 3_145_728 });
    await mount(api);
    await screen.findAllByRole("option");

    fireEvent.click(screen.getByRole("button", { name: "Clear history" }));

    const dialog = await screen.findByRole("alertdialog");
    expect(await within(dialog).findByText("12")).toBeTruthy();
    expect(within(dialog).getByText("3.0 MB")).toBeTruthy();
    expect(within(dialog).getByText("The open conversation is kept. This cannot be undone.")).toBeTruthy();
  });

  it("still ask when the size cannot be read, just without the figures", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    api.setUsage(null);
    await mount(api);
    await screen.findAllByRole("option");

    fireEvent.click(screen.getByRole("button", { name: "Clear history" }));

    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByText("The open conversation is kept. This cannot be undone.")).toBeTruthy();
    expect(within(dialog).queryByText("Space used")).toBeNull();
    expect(within(dialog).getByRole("button", { name: "Clear history" })).toBeTruthy();
  });

  it("mark the button that deletes as the dangerous one, and put the focus on Cancel", async () => {
    const api = createFakeHistory([listItem({ id: "a" })]);
    await mount(api);
    const row = (await screen.findAllByRole("option"))[0] as HTMLElement;

    fireEvent.click(within(row).getByRole("button", { name: "Delete" }));

    const dialog = await screen.findByRole("alertdialog");
    expect(within(dialog).getByRole("button", { name: "Delete" }).classList.contains("srx-hist__danger")).toBe(true);
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
  });
});

describe("header", () => {
  it("has the close button at the right end and no Esc hint", async () => {
    const api = createFakeHistory([]);
    await mount(api);

    const head = document.querySelector(".srx-hist__head") as HTMLElement;
    const last = head.lastElementChild as HTMLElement;
    expect(last.tagName).toBe("BUTTON");
    expect(last.getAttribute("aria-label")).toBe("Back to the conversation");
    expect(head.firstElementChild?.textContent).toBe("Conversation history");
    expect(within(head).queryByText("Esc")).toBeNull();
  });
});

describe("leaving", () => {
  it("goes back to the conversation on Esc", async () => {
    const api = createFakeHistory([]);
    const { onClose } = await mount(api);
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
  });

  it("shows the empty state", async () => {
    const api = createFakeHistory([]);
    await mount(api);
    expect(await screen.findByText("No conversations yet.")).toBeTruthy();
  });
});
