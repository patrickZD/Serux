import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import type { ExportSession, RecordLine } from "../export/api";
import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi } from "./fakeApi";
import type { MentionApi } from "./mention";
import type { ReferenceCard } from "./references";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const session: ExportSession = {
  sessionName: "20261122-100000-thor",
  deviceId: "thor",
  deviceName: "Thor",
  startedAt: "2026-11-22T10:00:00+08:00",
  inUse: true,
  connections: [
    { id: "ssh:lab", kind: "ssh", displayName: "lab", defaultFileName: "a.log" },
    { id: "serial:COM5", kind: "serial", displayName: "COM5", defaultFileName: "b.log" },
  ],
};
const other: ExportSession = { ...session, sessionName: "20261122-090000-other", deviceId: "other" };

const rows = (from: number, count: number): RecordLine[] =>
  Array.from({ length: count }, (_, i) => ({
    line: from + i,
    time: "2026-11-22T10:00:01.000+08:00",
    dir: "rx" as const,
    text: `row ${from + i}`,
  }));

interface Spy extends MentionApi {
  tail: Mock<MentionApi["tail"]>;
  range: Mock<MentionApi["range"]>;
  window: Mock<MentionApi["window"]>;
}

function spyApi(total = 400): Spy {
  return {
    list: async () => [other, session],
    tail: vi.fn(async (_s: string, _c: string, n: number) => ({ from: total - Math.min(n, total), count: Math.min(n, total) })),
    range: vi.fn(async () => ({ from: 5, count: 3 })),
    window: vi.fn(async (_s: string, _c: string, from: number, count: number) => rows(from, count)),
  };
}

function Host({
  api,
  mentions,
  device,
  isOpen,
}: {
  api: ReturnType<typeof createFakeAi>;
  mentions: MentionApi;
  device: string | null;
  /** Which connections still have a tab; absent means all of them. */
  isOpen?: (id: string) => boolean;
}) {
  const [refs, setRefs] = useState<ReferenceCard[]>([]);
  return (
    <AiPanel
      api={api}
      device={device}
      connectionOpen
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => undefined}
      onOpenSettings={() => undefined}
      references={refs}
      onReferencesChange={setRefs}
      mentionApi={mentions}
      connectionName={isOpen === undefined ? undefined : (id) => (isOpen(id) ? id : null)}
    />
  );
}

async function mount(
  mentions: MentionApi = spyApi(),
  device: string | null = "thor",
  isOpen?: (id: string) => boolean,
) {
  const api = createFakeAi(blankSnapshot());
  render(<Host api={api} mentions={mentions} device={device} isOpen={isOpen} />);
  await screen.findByRole("textbox");
  return { api, mentions };
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string, at = text.length) =>
  fireEvent.change(box(), { target: { value: text, selectionStart: at } });
const key = (k: string, extra: Record<string, unknown> = {}) => fireEvent.keyDown(box(), { key: k, ...extra });
const optionTexts = () => screen.getAllByRole("option").map((o) => o.textContent ?? "");
const cards = () => screen.queryByRole("list", { name: "Quoted terminal text" });

/** Opens the menu and picks the first connection. */
async function pickConnection(index = 0) {
  type("@");
  await screen.findByRole("listbox");
  await screen.findAllByRole("option");
  for (let i = 0; i < index; i += 1) {
    key("ArrowDown");
  }
  key("Enter");
}

describe("the @ menu: opening", () => {
  it("lists the connections of this tab's device in a listbox, and the box names the highlighted one", async () => {
    await mount();
    type("@");

    const list = await screen.findByRole("listbox");
    await screen.findAllByRole("option");
    expect(optionTexts()).toEqual(["lab", "COM5"]);
    expect(list.getAttribute("aria-label")).toBe("Quote terminal text");
    const active = box().getAttribute("aria-activedescendant");
    expect(active).not.toBeNull();
    expect(document.getElementById(active ?? "")?.textContent).toBe("lab");
    expect(box().getAttribute("aria-controls")).toBe(list.id);
  });

  it("opens after a space or at the start of a line", async () => {
    await mount();
    type("look at @", 9);

    expect(await screen.findByRole("listbox")).toBeTruthy();
  });

  it("does not open for an address such as a@b", async () => {
    await mount();
    type("a@b", 2);
    type("write to fae@lab.example");

    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("says so when there is no device tab", async () => {
    await mount(spyApi(), null);
    type("@");

    expect((await screen.findByRole("status")).textContent).toBe("Open a device tab first.");
    expect(screen.queryAllByRole("option")).toHaveLength(0);
  });

  it("says so when the device has no record to quote", async () => {
    await mount({ ...spyApi(), list: async () => [other] });
    type("@");

    expect((await screen.findByRole("status")).textContent).toBe("This device has no session record to quote yet.");
  });
});

describe("the @ menu: keys", () => {
  it("moves with Up and Down and wraps around", async () => {
    await mount();
    type("@");
    await screen.findAllByRole("option");

    key("ArrowDown");
    expect(screen.getAllByRole("option")[1]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowDown");
    expect(screen.getAllByRole("option")[0]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowUp");
    expect(screen.getAllByRole("option")[1]?.getAttribute("aria-selected")).toBe("true");
  });

  it("closes on Escape and keeps what was typed, without the panel's own Escape", async () => {
    await mount();
    type("see @");
    await screen.findAllByRole("option");

    key("Escape");

    expect(screen.queryByRole("listbox")).toBeNull();
    expect(box().value).toBe("see @");
  });

  it("does not take Enter while an input method is composing", async () => {
    const { api } = await mount();
    type("@");
    await screen.findAllByRole("option");

    key("Enter", { isComposing: true });

    expect(screen.getAllByRole("option")).toHaveLength(2);
    expect(box().value).toBe("@");
    expect(api.calls).toEqual([]);
  });

  it("a click on an option picks it like Enter", async () => {
    await mount();
    type("@");
    fireEvent.click((await screen.findAllByRole("option"))[1] as HTMLElement);

    expect(optionTexts()).toEqual(["Last 50 lines", "Last 200 lines", "A time range…"]);
  });
});

describe("the @ menu: last N lines", () => {
  it("offers the presets after a connection is picked", async () => {
    await mount();
    await pickConnection();

    expect(optionTexts()).toEqual(["Last 50 lines", "Last 200 lines", "A time range…"]);
  });

  it("makes a card from the end of the record, takes the @ out of the box and leaves the rest", async () => {
    const { mentions } = await mount();
    type("why is @", 8);
    await screen.findAllByRole("option");
    key("Enter");
    key("Enter");

    await waitFor(() => expect(cards()).not.toBeNull());
    expect(box().value).toBe("why is ");
    expect(screen.queryByRole("listbox")).toBeNull();
    const card = cards() as HTMLElement;
    expect(card.textContent).toContain("Thor · ssh:lab");
    expect(card.textContent).toContain("Lines 50");
    expect((mentions as Spy).tail).toHaveBeenCalledWith(session.sessionName, "ssh:lab", 50);
    expect((mentions as Spy).window).toHaveBeenCalledWith(session.sessionName, "ssh:lab", 350, 50);
  });

  it("quotes 200 lines, the most a card holds", async () => {
    const { mentions } = await mount();
    await pickConnection(1);
    key("ArrowDown");
    key("Enter");

    await waitFor(() => expect(cards()).not.toBeNull());
    expect((mentions as Spy).tail).toHaveBeenCalledWith(session.sessionName, "serial:COM5", 200);
    expect((cards() as HTMLElement).textContent).toContain("Lines 200");
  });

  it("quoting the same lines twice leaves one card", async () => {
    await mount();
    await pickConnection();
    key("Enter");
    await waitFor(() => expect(cards()).not.toBeNull());

    await pickConnection();
    key("Enter");
    await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(1));
  });

  it("tells the person when the record is empty and makes no card", async () => {
    await mount({ ...spyApi(), tail: vi.fn(async () => ({ from: 0, count: 0 })) });
    await pickConnection();
    key("Enter");

    expect((await screen.findByRole("alert")).textContent).toBe("There are no lines in that range.");
    expect(cards()).toBeNull();
  });
});

describe("the @ menu: a time range", () => {
  async function openForm() {
    await pickConnection();
    key("ArrowDown");
    key("ArrowDown");
    key("Enter");
    return { from: await screen.findByLabelText("From"), to: screen.getByLabelText("To") };
  }

  it("asks for a start and an end and quotes the lines between them, in local time", async () => {
    const { mentions } = await mount();
    const { from, to } = await openForm();
    fireEvent.change(from, { target: { value: "2026-11-22T10:00" } });
    fireEvent.change(to, { target: { value: "2026-11-22T10:05" } });

    fireEvent.click(screen.getByRole("button", { name: "Quote" }));

    await waitFor(() => expect(cards()).not.toBeNull());
    expect((mentions as Spy).range).toHaveBeenCalledWith(
      session.sessionName,
      "ssh:lab",
      new Date("2026-11-22T10:00").getTime(),
      new Date("2026-11-22T10:05").getTime(),
    );
    expect((mentions as Spy).window).toHaveBeenCalledWith(session.sessionName, "ssh:lab", 5, 3);
    expect(box().value).toBe("");
  });

  it("refuses an empty or reversed range without asking the backend", async () => {
    const { mentions } = await mount();
    const { from, to } = await openForm();

    fireEvent.click(screen.getByRole("button", { name: "Quote" }));
    expect((await screen.findByRole("alert")).textContent).toBe("Fill in a start and an end, and the start must not be later.");
    fireEvent.change(from, { target: { value: "2026-11-22T10:10" } });
    fireEvent.change(to, { target: { value: "2026-11-22T10:00" } });
    fireEvent.click(screen.getByRole("button", { name: "Quote" }));

    expect((mentions as Spy).range).not.toHaveBeenCalled();
    expect(cards()).toBeNull();
  });

  it("refuses more than 200 lines, says so, and reads none of them", async () => {
    const wide = { ...spyApi(), range: vi.fn(async () => ({ from: 0, count: 201 })) };
    await mount(wide);
    const { from, to } = await openForm();
    fireEvent.change(from, { target: { value: "2026-11-22T09:00" } });
    fireEvent.change(to, { target: { value: "2026-11-22T11:00" } });

    fireEvent.click(screen.getByRole("button", { name: "Quote" }));

    expect((await screen.findByRole("alert")).textContent).toBe("That is more than 200 lines. Pick a shorter range.");
    expect(wide.window).not.toHaveBeenCalled();
    expect(cards()).toBeNull();
    expect(screen.getByLabelText("From")).toBeTruthy();
  });

  it("closes on Escape and keeps the box as it was", async () => {
    await mount();
    await openForm();

    fireEvent.keyDown(screen.getByLabelText("From"), { key: "Escape" });

    expect(screen.queryByLabelText("From")).toBeNull();
    expect(box().value).toBe("@");
  });
});

describe("the @ menu: no network", () => {
  it("quotes without sending anything to the model", async () => {
    const { api } = await mount();
    await pickConnection();
    key("Enter");
    await waitFor(() => expect(cards()).not.toBeNull());

    expect(api.calls).toEqual([]);
    expect(api.previewCalls).toEqual([]);
  });
});

// DESIGN.md 3.6 (maintainer 2026-12-07): a session keeps a row for every connection it opened, so
// a reconnected tab shows twice under one name. The open one comes first; a closed one stays
// quotable (its record is still there) and says it is closed.
describe("the @ menu: open and closed connections", () => {
  const reconnected: ExportSession = {
    ...session,
    connections: [
      { id: "serial:old", kind: "serial", displayName: "COM5", defaultFileName: "a.log" },
      { id: "ssh:lab", kind: "ssh", displayName: "lab", defaultFileName: "b.log" },
      { id: "serial:new", kind: "serial", displayName: "COM5", defaultFileName: "c.log" },
    ],
  };
  const api = (): MentionApi => ({ ...spyApi(), list: async () => [reconnected] });

  it("lists the open connections first and marks the closed one", async () => {
    await mount(api(), "thor", (id) => id !== "serial:old");
    type("@");
    await screen.findAllByRole("option");

    expect(optionTexts()).toEqual(["lab", "COM5", "COM5 (closed)"]);
  });

  it("marks nothing when the window does not say which tabs are open", async () => {
    await mount(api());
    type("@");
    await screen.findAllByRole("option");

    expect(optionTexts()).toEqual(["COM5", "lab", "COM5"]);
  });

  it("still quotes the closed connection", async () => {
    const mentions = api();
    await mount(mentions, "thor", (id) => id !== "serial:old");
    await pickConnection(2);

    key("Enter");
    await waitFor(() => expect((mentions as Spy).tail).toHaveBeenCalled());
    expect((mentions as Spy).tail.mock.calls[0]?.[1]).toBe("serial:old");
  });
});
