import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory, type FakeHistory } from "./fakeHistory";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

async function mount(): Promise<{ api: FakeAi; history: FakeHistory }> {
  const api = createFakeAi(blankSnapshot());
  const history = createFakeHistory();
  api.setOptions([
    { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b", protocol: "openai", analysisOnly: false },
    { id: "cloud", name: "Cloud", model: "gpt-x", protocol: "openai", analysisOnly: false },
  ]);
  render(
    <AiPanel api={api} history={history} device={null} connectionOpen={false} endpointsVersion={0}
      collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
  );
  await screen.findByRole("textbox");
  return { api, history };
}

const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
const type = (text: string) => fireEvent.change(box(), { target: { value: text, selectionStart: text.length } });
const key = (k: string, extra: Record<string, unknown> = {}) => fireEvent.keyDown(box(), { key: k, ...extra });
const options = () => screen.getAllByRole("option").map((o) => o.textContent ?? "");

describe("slash menu: opening and moving", () => {
  it("opens on a slash with a listbox of the five commands, and the box points at the highlighted one", async () => {
    await mount();
    type("/");
    const list = screen.getByRole("listbox");
    expect(within(list).getAllByRole("option")).toHaveLength(5);
    expect(options()[0]).toContain("/resume");
    expect(box().getAttribute("aria-activedescendant")).toBe(screen.getAllByRole("option")[0]?.id);
    expect(screen.getAllByRole("option")[0]?.getAttribute("aria-selected")).toBe("true");
  });

  it("filters as the person types", async () => {
    await mount();
    type("/ne");
    expect(options()).toHaveLength(1);
    expect(options()[0]).toContain("/new");
  });

  it("moves with Up and Down and wraps around", async () => {
    await mount();
    type("/");
    key("ArrowUp");
    expect(screen.getAllByRole("option")[4]?.getAttribute("aria-selected")).toBe("true");
    key("ArrowDown");
    expect(screen.getAllByRole("option")[0]?.getAttribute("aria-selected")).toBe("true");
  });

  it("stays closed for ordinary text and once a space follows the command", async () => {
    await mount();
    type("hello");
    expect(screen.queryByRole("listbox")).toBeNull();
    type("/resume eth");
    expect(screen.queryByRole("listbox")).toBeNull();
  });

  it("closes on Esc, keeps the text, and does not stop a running turn", async () => {
    const { api } = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    });
    type("/ne");
    key("Escape");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(box().value).toBe("/ne");
    expect(api.calls).toEqual([]);
  });

  it("completes with Tab: the name and a space, nothing runs", async () => {
    const { api } = await mount();
    type("/ne");
    key("Tab");
    expect(box().value).toBe("/new ");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(api.calls).toEqual([]);
  });

  it("does not take Enter while an input method is composing", async () => {
    const { api } = await mount();
    type("/new");
    key("Enter", { isComposing: true });
    expect(api.calls).toEqual([]);
    expect(box().value).toBe("/new");
  });
});

describe("slash menu: running the commands locally", () => {
  it("/new starts a new conversation, clears the box and sends nothing to the model", async () => {
    const { api } = await mount();
    type("/new");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["new"]));
    expect(box().value).toBe("");
  });

  it("Enter runs the highlighted command, not the typed text", async () => {
    const { api } = await mount();
    type("/s");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["stop"]));
  });

  it("/stop works while a turn runs, and the box stays usable", async () => {
    const { api } = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    });
    expect(box().disabled).toBe(false);
    type("/stop");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["stop"]));
  });

  it("/resume opens the history; the words after it go into the search box", async () => {
    const { api } = await mount();
    type("/resume eth0 down");
    key("Enter");
    const search = (await screen.findByRole("searchbox")) as HTMLInputElement;
    expect(search.value).toBe("eth0 down");
    expect(api.calls).toEqual([]);
  });

  it("/resume from the menu opens the history with an empty search", async () => {
    await mount();
    type("/");
    key("Enter");
    expect(((await screen.findByRole("searchbox")) as HTMLInputElement).value).toBe("");
  });

  it("/model opens the model picker; picking an endpoint switches to it", async () => {
    const { api } = await mount();
    type("/model");
    key("Enter");
    const list = await screen.findByRole("listbox", { name: "Model" });
    fireEvent.click(within(list).getByRole("option", { name: /Cloud/ }));
    await waitFor(() => expect(api.calls).toEqual(["switch:cloud"]));
    await waitFor(() => expect(screen.queryByRole("listbox", { name: "Model" })).toBeNull());
  });

  it("/help adds a note that lists the commands and sends nothing", async () => {
    const { api } = await mount();
    type("/help");
    key("Enter");
    const note = await screen.findByText(/Commands in this box/);
    expect(note.closest(".srx-ai__notice")?.textContent).toContain("/resume");
    expect(api.calls).toEqual([]);
    expect(box().value).toBe("");
  });
});

describe("slash menu: what is not a command", () => {
  it("does not send an unknown command, says so, and keeps the text", async () => {
    const { api } = await mount();
    type("/nope");
    key("Enter");
    expect(await screen.findByText("No such command: /nope. Type / to see the commands.")).toBeTruthy();
    expect(api.calls).toEqual([]);
    expect(box().value).toBe("/nope");
  });

  it("sends text with a leading space as a message, without the space", async () => {
    const { api } = await mount();
    type(" /etc/hosts");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["send:/etc/hosts"]));
  });

  it("sends a slash path with more words as a message", async () => {
    const { api } = await mount();
    type("/etc/hosts how is it read");
    key("Enter");
    await waitFor(() => expect(api.calls).toEqual(["send:/etc/hosts how is it read"]));
  });

  it("answers plain text while a turn runs with the busy notice and keeps it in the box", async () => {
    const { api } = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" });
    });
    api.failNext("busy");
    type("and another thing");
    key("Enter");
    expect(await screen.findByText("The previous turn is still running.")).toBeTruthy();
    expect(box().value).toBe("and another thing");
  });
});
