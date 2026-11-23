import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Endpoints } from "./Endpoints";
import type { EndpointList, EndpointsApi, EndpointView, TestEvent } from "./endpointsApi";

const KEY = "sk-CANARY-live-91c4";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const view = (over: Partial<EndpointView> = {}): EndpointView => ({
  id: "main",
  name: "Claude",
  protocol: "anthropic",
  baseUrl: "https://api.anthropic.com",
  model: "claude-opus-5-5",
  location: "cloud",
  hasKey: true,
  effort: null,
  compat: null,
  proxy: null,
  fallbacks: null,
  contextTokens: null,
  tools: "yes",
  isDefault: true,
  ...over,
});

const lab = (over: Partial<EndpointView> = {}): EndpointView =>
  view({
    id: "lab",
    name: "Lab vLLM",
    protocol: "openai",
    baseUrl: "http://127.0.0.1:8000/v1",
    model: "qwen3",
    location: "private",
    hasKey: false,
    contextTokens: 32768,
    tools: "unknown",
    isDefault: false,
    ...over,
  });

const listOf = (endpoints: EndpointView[], problem: string | null = null): EndpointList => ({
  endpoints,
  default: endpoints.find((e) => e.isDefault)?.id ?? null,
  problem,
});

const setup = (endpoints: EndpointView[] = [view(), lab()], over: Partial<EndpointsApi> = {}) => {
  const api: EndpointsApi = {
    list: vi.fn(async () => listOf(endpoints)),
    save: vi.fn(async () => view()),
    remove: vi.fn(async () => undefined),
    setDefault: vi.fn(async () => undefined),
    test: vi.fn(async () => undefined),
    ...over,
  };
  render(<Endpoints api={api} />);
  return api;
};

const row = (name: string) => screen.getByRole("listitem", { name });

describe("Endpoints section", () => {
  it("says there are none yet and offers to add one", async () => {
    setup([]);
    expect(await screen.findByText(/No endpoints yet/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add endpoint" })).toBeTruthy();
  });

  it("lists each endpoint with its model, whether a key is saved, and which one is the default", async () => {
    setup();
    const claude = within(await screen.findByRole("listitem", { name: "Claude" }));
    expect(claude.getByText("claude-opus-5-5")).toBeTruthy();
    expect(claude.getByText("Default")).toBeTruthy();
    expect(claude.getByText("Key saved")).toBeTruthy();
    const labRow = within(row("Lab vLLM"));
    expect(labRow.getByText("No key")).toBeTruthy();
    expect(labRow.queryByText("Default")).toBeNull();
  });

  it("names the list for what it holds, not after the Add button", async () => {
    setup();
    expect(await screen.findByRole("list", { name: "Model endpoints" })).toBeTruthy();
  });

  it("asks an untested OpenAI-compatible endpoint to be tested before the AI can read the terminal", async () => {
    setup();
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    expect(labRow.getByText(/Test the connection so the AI can read the terminal/)).toBeTruthy();
    expect(labRow.queryByText("Analysis only")).toBeNull();
  });

  it("marks an endpoint that does not call tools as analysis only", async () => {
    setup([view(), lab({ tools: "no" })]);
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    expect(labRow.getByText("Analysis only")).toBeTruthy();
  });

  it("shows why the file was not used", async () => {
    setup([], undefined);
    cleanup();
    const api: EndpointsApi = {
      list: vi.fn(async () => listOf([], "effort must be one of: low, medium")),
      save: vi.fn(),
      remove: vi.fn(),
      setDefault: vi.fn(),
      test: vi.fn(),
    };
    render(<Endpoints api={api} />);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("effort must be one of");
  });

  it("shows a failure to read the list", async () => {
    setup([], { list: vi.fn(async () => Promise.reject({ code: "storage", message: "x" })) });
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toMatch(/could not be read or written/i);
  });
});

describe("adding an endpoint", () => {
  const open = async (endpoints: EndpointView[] = []) => {
    const api = setup(endpoints);
    fireEvent.click(await screen.findByRole("button", { name: "Add endpoint" }));
    return api;
  };

  const fill = () => {
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "My Claude" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://api.anthropic.com" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: KEY } });
  };

  it("sends what was typed, with the key as a set change, and the key is gone afterwards", async () => {
    const api = await open();
    fill();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalledTimes(1));
    expect(api.save).toHaveBeenCalledWith(
      expect.objectContaining({
        id: null,
        name: "My Claude",
        protocol: "anthropic",
        baseUrl: "https://api.anthropic.com",
        model: "claude-opus-5-5",
        location: "cloud",
        key: { kind: "set", value: KEY },
      }),
    );
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());
    expect(document.body.innerHTML).not.toContain(KEY);
    expect(screen.queryByDisplayValue(KEY)).toBeNull();
  });

  it("hides the key while it is typed", async () => {
    await open();
    expect(screen.getByLabelText("API key").getAttribute("type")).toBe("password");
  });

  it("offers thinking effort for Anthropic and the context size for an OpenAI-compatible endpoint", async () => {
    await open();
    expect(screen.getByLabelText("Thinking effort")).toBeTruthy();
    expect(screen.queryByLabelText("Context size (tokens)")).toBeNull();
    fireEvent.change(screen.getByLabelText("Protocol"), { target: { value: "openai" } });
    expect(screen.getByLabelText("Context size (tokens)")).toBeTruthy();
    expect(screen.queryByLabelText("Thinking effort")).toBeNull();
  });

  it("sends no Anthropic-only setting for an OpenAI-compatible endpoint", async () => {
    const api = await open();
    fireEvent.change(screen.getByLabelText("Protocol"), { target: { value: "openai" } });
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Lab" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "http://127.0.0.1:8000/v1" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "qwen3" } });
    fireEvent.change(screen.getByLabelText("Context size (tokens)"), { target: { value: "32768" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(
      expect.objectContaining({
        protocol: "openai",
        effort: null,
        compat: null,
        fallbacks: null,
        contextTokens: 32768,
        key: { kind: "keep" },
      }),
    );
  });

  it("keeps the form open and shows the reason when the save is refused", async () => {
    const api = await open();
    (api.save as ReturnType<typeof vi.fn>).mockRejectedValueOnce({
      code: "invalid",
      message: "base_url must be https://host",
    });
    fill();
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Not saved");
    // The reason is said in the window's words, not in the backend's English sentence.
    expect(alert.textContent).toContain("The address must be https://host");
    expect(alert.textContent).not.toContain("base_url must be");
    expect(screen.getByLabelText("Name")).toBeTruthy();
  });

  it("closes the form without saving on cancel", async () => {
    const api = await open();
    fill();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByLabelText("Name")).toBeNull();
    expect(api.save).not.toHaveBeenCalled();
    expect(document.body.innerHTML).not.toContain(KEY);
  });
});

describe("editing an endpoint", () => {
  const edit = async () => {
    const api = setup();
    const claude = within(await screen.findByRole("listitem", { name: "Claude" }));
    fireEvent.click(claude.getByRole("button", { name: "Edit" }));
    return api;
  };

  it("shows that a key is saved, never the key, and keeps it when saved untouched", async () => {
    const api = await edit();
    expect(screen.getByText("Key saved")).toBeTruthy();
    expect(screen.queryByLabelText("API key")).toBeNull();
    expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("Claude");
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ id: "main", key: { kind: "keep" } }));
  });

  it("replaces the key only after Replace key and typing a new one", async () => {
    const api = await edit();
    fireEvent.click(screen.getByRole("button", { name: "Replace key" }));
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: KEY } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(
      expect.objectContaining({ id: "main", key: { kind: "set", value: KEY } }),
    );
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());
    expect(document.body.innerHTML).not.toContain(KEY);
  });

  it("an empty replacement does not wipe the saved key", async () => {
    const api = await edit();
    fireEvent.click(screen.getByRole("button", { name: "Replace key" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ key: { kind: "keep" } }));
  });

  it("deletes the saved key on Delete key", async () => {
    const api = await edit();
    fireEvent.click(screen.getByRole("button", { name: "Delete key" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ key: { kind: "remove" } }));
  });
});

describe("delete, default and test", () => {
  it("asks before deleting and deletes only on confirmation", async () => {
    const api = setup();
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Delete" }));
    expect(screen.getByText(/Delete Lab vLLM\?/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Keep" }));
    expect(api.remove).not.toHaveBeenCalled();
    fireEvent.click(within(row("Lab vLLM")).getByRole("button", { name: "Delete" }));
    fireEvent.click(screen.getByRole("button", { name: "Delete endpoint" }));
    await waitFor(() => expect(api.remove).toHaveBeenCalledWith("lab"));
  });

  it("sets the default and reads the list again", async () => {
    const api = setup();
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Set as default" }));
    await waitFor(() => expect(api.setDefault).toHaveBeenCalledWith("lab"));
    await waitFor(() => expect(api.list).toHaveBeenCalledTimes(2));
  });

  it("says only that the test connected, in green, and never shows what the model answered", async () => {
    const test = vi.fn(async (_id: string, on: (e: TestEvent) => void) => {
      on({ kind: "toolsProbed", tools: "no" });
      on({ kind: "text", text: "po" });
      on({ kind: "text", text: "ng" });
      on({ kind: "done", inputTokens: 5, outputTokens: 2 });
    });
    const api = setup([view(), lab()], { test });
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Test connection" }));
    const ok = await within(row("Lab vLLM")).findByText("Test connected");
    expect(api.test).toHaveBeenCalledWith("lab", expect.any(Function));
    expect(ok.classList.contains("srx-ep__ok")).toBe(true);
    expect(row("Lab vLLM").textContent).not.toMatch(/pong/);
    // What was learned about tools is still told.
    expect(within(row("Lab vLLM")).getByText(/does not call tools/)).toBeTruthy();
    await waitFor(() => expect(api.list).toHaveBeenCalledTimes(2));
  });

  it("shows no part of the answer while the test is still running", async () => {
    let on: (e: TestEvent) => void = () => {};
    let finish: () => void = () => {};
    const test = vi.fn(
      (_id: string, handler: (e: TestEvent) => void) =>
        new Promise<void>((resolve) => {
          on = handler;
          finish = resolve;
        }),
    );
    setup([view(), lab()], { test });
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Test connection" }));
    await within(row("Lab vLLM")).findByRole("button", { name: "Testing…" });

    act(() => on({ kind: "text", text: "po" }));

    expect(row("Lab vLLM").textContent).not.toMatch(/po/);
    expect(within(row("Lab vLLM")).queryByText("Test connected")).toBeNull();
    finish();
  });

  it("disables the button while a test runs", async () => {
    let finish: () => void = () => {};
    const test = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)));
    setup([view(), lab()], { test });
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Test connection" }));
    const busy = await within(row("Lab vLLM")).findByRole("button", { name: "Testing…" });
    expect((busy as HTMLButtonElement).disabled).toBe(true);
    finish();
    await waitFor(() => expect(within(row("Lab vLLM")).getByRole("button", { name: "Test connection" })).toBeTruthy());
  });

  it("explains a failed test in plain words and never shows the raw message", async () => {
    const test = vi.fn(async () => Promise.reject({ code: "networkDisabled", message: "RAW-INTERNAL-TEXT" }));
    setup([view(), lab()], { test });
    const claude = within(await screen.findByRole("listitem", { name: "Claude" }));
    fireEvent.click(claude.getByRole("button", { name: "Test connection" }));
    const alert = await within(row("Claude")).findByRole("alert");
    expect(alert.textContent).toMatch(/network access is turned off/i);
    expect(alert.textContent).not.toContain("RAW-INTERNAL-TEXT");
  });
});
