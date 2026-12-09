import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import { AiPanel } from "./AiPanel";
import type { EndpointOption } from "./api";
import { blankSnapshot, createFakeAi, type FakeAi } from "./fakeApi";
import { createFakeHistory } from "./fakeHistory";

const OPTIONS: EndpointOption[] = [
  { id: "lab", name: "Lab vLLM", model: "qwen2.5-32b", protocol: "openai", analysisOnly: false },
  { id: "ollama", name: "Local Ollama", model: "llama3", protocol: "openai", analysisOnly: true },
  { id: "claude", name: "Claude", model: "claude-opus-5-5", protocol: "anthropic", analysisOnly: false },
];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

/** What the panel was asked to save for a device, as `[device, endpoint]`. */
type Remembered = [string, string][];

async function mount(
  over: { device?: string | null; deviceEndpoint?: string | null } = {},
): Promise<FakeAi & { remembered: Remembered }> {
  const remembered: Remembered = [];
  const api = Object.assign(createFakeAi(blankSnapshot()), { remembered });
  api.setOptions(OPTIONS);
  render(
    <AiPanel
      api={api}
      history={createFakeHistory()}
      device={over.device === undefined ? "thor" : over.device}
      deviceEndpoint={over.deviceEndpoint ?? null}
      onRememberEndpoint={async (device, endpoint) => void remembered.push([device, endpoint])}
      connectionOpen={false}
      endpointsVersion={0}
      collapsed={false}
      onToggle={() => {}}
      onOpenSettings={() => {}}
    />,
  );
  await screen.findByRole("textbox");
  return api;
}

const picker = () => screen.getByRole("button", { name: /qwen2\.5-32b|llama3|claude-opus/ });

/** DESIGN.md 3.6 (2026-12-08): the list shows providers; a model is chosen in the provider's submenu. */
async function openProvider(name: string): Promise<HTMLElement> {
  const row = await screen.findByRole("menuitem", { name: new RegExp(name) });
  fireEvent.mouseEnter(row);
  return screen.findByRole("listbox", { name: "Model" });
}

describe("model picker (T59, DESIGN.md 3.6)", () => {
  // DESIGN.md §3.6 (2026-12-02): the button names the model only. Skills are in the opened list.
  it("shows the model of the endpoint in use", async () => {
    await mount();

    expect(await screen.findByRole("button", { name: "qwen2.5-32b" })).toBeTruthy();
  });

  it("lists the configured endpoints and marks the one that only analyses", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    // The first level names the providers only; no model shows before one is opened.
    expect(await screen.findAllByRole("menuitem")).toHaveLength(3);
    expect(screen.queryByRole("option")).toBeNull();
    const ollama = within(await openProvider("Local Ollama")).getByRole("option", { name: /llama3/ });
    expect(within(ollama).getByText("Analysis only")).toBeTruthy();
    const lab = within(await openProvider("Lab vLLM")).getByRole("option", { name: /qwen2\.5-32b/ });
    expect(lab.getAttribute("aria-selected")).toBe("true");
  });

  it("switches inside the same protocol and remembers the choice for the device", async () => {
    const api = await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    await openProvider("Local Ollama");
    fireEvent.click(await screen.findByRole("option", { name: /llama3/ }));

    await waitFor(() => expect(api.remembered).toEqual([["thor", "ollama"]]));
    expect(api.calls).toEqual(["switch:ollama"]);
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("switches without remembering anything when there is no device", async () => {
    const api = await mount({ device: null });
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    await openProvider("Local Ollama");
    fireEvent.click(await screen.findByRole("option", { name: /llama3/ }));

    await waitFor(() => expect(api.calls).toEqual(["switch:ollama"]));
    expect(api.remembered).toEqual([]);
  });

  // ADR-0060: another kind of endpoint keeps the conversation too, so no option warns of a new one.
  it("marks no endpoint of another kind as opening a new conversation", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const list = await openProvider("Anthropic");
    expect(within(list).getByRole("option", { name: /claude-opus/ })).toBeTruthy();
    expect(within(list).queryByText("Opens a new conversation")).toBeNull();
  });

  it("does not remember a choice the backend refused", async () => {
    const api = await mount();
    api.failNext("busy");
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    await openProvider("Local Ollama");
    fireEvent.click(await screen.findByRole("option", { name: /llama3/ }));

    expect(await screen.findByText("The previous turn is still running.")).toBeTruthy();
    expect(api.calls).toEqual(["switch:ollama"]);
    expect(api.remembered).toEqual([]);
  });

  it("closes on Esc and on a click outside, and keeps the choice as it was", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));
    fireEvent.keyDown(await screen.findByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(picker());
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("stays on while a question card waits, and the card names the model just chosen", async () => {
    const api = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "lab", model: "qwen2.5-32b" });
      api.emit({
        type: "item_completed",
        item: {
          kind: "tool_call",
          itemId: 2,
          callId: "q",
          name: "ask_user",
          input: "{}",
          state: "asking",
          summary: "",
          ask: {
            kind: "questions",
            subject: "",
            questions: [{ question: "Which port?", kind: "single", options: ["eth0"] }],
          },
        },
      });
    });

    expect((picker() as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(picker());
    await openProvider("Anthropic");
    fireEvent.click(await screen.findByRole("option", { name: /claude-opus/ }));

    expect(await screen.findByRole("button", { name: "claude-opus-5-5" })).toBeTruthy();
    expect(screen.getByText("Asked by qwen2.5-32b · you just switched to claude-opus-5-5")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Let claude-opus-5-5 ask again" })).toBeTruthy();
  });

  it("is off while a turn runs, because the backend only switches when idle", async () => {
    const api = await mount();
    await act(async () => {
      api.emit({ type: "turn_started", turn: 1, endpoint: "lab", model: "qwen2.5-32b" });
    });

    expect((picker() as HTMLButtonElement).disabled).toBe(true);
  });

  it("starts from the endpoint saved for the device when the conversation has none yet", async () => {
    await mount({ deviceEndpoint: "claude" });

    expect(await screen.findByRole("button", { name: "claude-opus-5-5" })).toBeTruthy();
  });

  it("opens from the /model command", async () => {
    await mount();
    const box = await screen.findByRole("textbox");
    fireEvent.change(box, { target: { value: "/model" } });
    fireEvent.keyDown(box, { key: "Enter" });

    expect(await screen.findByRole("menu", { name: "Model" })).toBeTruthy();
  });

  it("lists providers on the first level: claude under Anthropic, the rest by endpoint name", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const rows = (await screen.findAllByRole("menuitem")).map((r) => r.textContent ?? "");
    expect(rows).toHaveLength(3);
    expect(rows.some((r) => r.includes("Anthropic"))).toBe(true);
  });

  it("opens a provider on hover and on a click, and shows only that provider's models", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const anthropic = await openProvider("Anthropic");
    expect(within(anthropic).getAllByRole("option")).toHaveLength(1);
    fireEvent.click(screen.getByRole("menuitem", { name: /Local Ollama/ }));
    const ollama = await screen.findByRole("listbox", { name: "Model" });
    expect(within(ollama).getAllByRole("option")).toHaveLength(1);
    expect(within(ollama).getByRole("option", { name: /llama3/ })).toBeTruthy();
  });

  it("keeps the submenu open when the pointer leaves the row, until another provider is entered", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const row = await screen.findByRole("menuitem", { name: /Anthropic/ });
    fireEvent.mouseEnter(row);
    fireEvent.mouseLeave(row);
    expect(screen.getByRole("listbox", { name: "Model" })).toBeTruthy();
    fireEvent.mouseEnter(screen.getByRole("menuitem", { name: /Local Ollama/ }));
    expect(within(screen.getByRole("listbox", { name: "Model" })).getByRole("option", { name: /llama3/ })).toBeTruthy();
  });

  it("opens and closes a provider from the keyboard", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const row = await screen.findByRole("menuitem", { name: /Anthropic/ });
    fireEvent.keyDown(row, { key: "ArrowRight" });
    const list = await screen.findByRole("listbox", { name: "Model" });
    fireEvent.keyDown(within(list).getByRole("option", { name: /claude-opus/ }), { key: "ArrowLeft" });
    expect(screen.queryByRole("listbox")).toBeNull();
    fireEvent.keyDown(row, { key: "Enter" });
    expect(await screen.findByRole("listbox", { name: "Model" })).toBeTruthy();
  });

  it("marks the provider row that holds the model in use", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    expect((await screen.findByRole("menuitem", { name: /Lab vLLM/ })).getAttribute("data-current")).toBe("true");
    expect(screen.getByRole("menuitem", { name: /Anthropic/ }).getAttribute("data-current")).toBeNull();
  });

  it("goes straight to the models when only one provider is configured", async () => {
    const api = createFakeAi(blankSnapshot());
    api.setOptions([OPTIONS[0]!]);
    render(
      <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
        collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
    );
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    expect(await screen.findByRole("option", { name: /qwen2\.5-32b/ })).toBeTruthy();
    expect(screen.queryByRole("menuitem")).toBeNull();
  });

  it("filters models with the search input", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const search = await screen.findByPlaceholderText("Search models");
    fireEvent.change(search, { target: { value: "claude" } });

    // A query lays the hits out flat: no provider rows to open first.
    const list = screen.getByRole("listbox", { name: "Model" });
    const options = within(list).getAllByRole("option");
    expect(options).toHaveLength(1);
    expect(within(options[0]!).getByText("claude-opus-5-5")).toBeTruthy();
    expect(screen.queryByRole("menuitem")).toBeNull();

    fireEvent.change(search, { target: { value: "" } });
    expect(screen.getAllByRole("menuitem")).toHaveLength(3);
  });

  it("shows tooltip with model info on hover for known models", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const list = await openProvider("Anthropic");
    const claudeOption = within(list).getByRole("option", { name: /claude-opus-5-5/ });
    // The tooltip is rendered inside the option as a child.
    const tooltip = within(claudeOption).getByRole("tooltip");
    expect(tooltip).toBeTruthy();
    expect(within(tooltip).getByText("Context: 200K")).toBeTruthy();
    expect(within(tooltip).getByText("Vision")).toBeTruthy();
    expect(within(tooltip).getByText("Thinking")).toBeTruthy();
  });

  it("does not show tooltip for unknown models", async () => {
    await mount();
    fireEvent.click(await screen.findByRole("button", { name: /qwen2\.5-32b/ }));

    const list = await openProvider("Lab vLLM");
    const labOption = within(list).getByRole("option", { name: /qwen2\.5-32b/ });
    expect(within(labOption).queryByRole("tooltip")).toBeNull();
  });
});

describe("near the context limit (T59, DESIGN.md 4.9.12)", () => {
  it("offers a new conversation next to the notice, and starts one on the button", async () => {
    const api = createFakeAi(
      blankSnapshot({ items: [{ kind: "notice", itemId: 5, notice: "context_near", text: "" }] }),
    );
    render(
      <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
        collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
    );

    fireEvent.click(await screen.findByRole("button", { name: "Start a new conversation" }));

    await waitFor(() => expect(api.calls).toContain("new"));
  });

  it("puts no button on other notices", async () => {
    const api = createFakeAi(blankSnapshot({ items: [{ kind: "notice", itemId: 5, notice: "compacted", text: "" }] }));
    render(
      <AiPanel api={api} history={createFakeHistory()} device={null} connectionOpen={false} endpointsVersion={0}
        collapsed={false} onToggle={() => {}} onOpenSettings={() => {}} />,
    );

    await screen.findByText("Earlier content was condensed");
    expect(screen.queryByRole("button", { name: "Start a new conversation" })).toBeNull();
  });
});
