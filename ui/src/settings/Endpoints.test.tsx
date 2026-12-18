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
  proxy: null,
  contextTokens: null,
  maxOutputTokens: null,
  tools: "yes",
  vision: false,
  isDefault: true,
  ...over,
});

const ALL_EFFORTS = ["low", "medium", "high", "xhigh", "max"];
const BEFORE_XHIGH = ["low", "medium", "high", "max"];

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
    vision: false,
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
    efforts: vi.fn(async (model: string) => (model === "" ? [] : ALL_EFFORTS)),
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
    // The model and web search sections add things the same way, so the button is the same one
    // (maintainer 2026-11-28: they looked different).
    expect(screen.getByRole("button", { name: "Add endpoint" }).className).toBe("srx-ws__btn srx-ws__btn--pri");
  });

  it("points to a model service while there is no endpoint, and not once there is one", async () => {
    setup([]);
    expect(await screen.findByRole("link", { name: /AICodeWith/ })).toBeTruthy();
    cleanup();
    setup();
    await screen.findByRole("listitem", { name: "Claude" });
    expect(screen.queryByRole("link", { name: /AICodeWith/ })).toBeNull();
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

  it("shows no tools hint and no analysis-only badge on an untested OpenAI-compatible endpoint", async () => {
    setup();
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    expect(labRow.queryByText(/Test the connection so the AI can read the terminal/)).toBeNull();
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
      efforts: vi.fn(),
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

  it("offers thinking effort for both protocols and the context size for OpenAI-compatible endpoints", async () => {
    await open();
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    expect(await screen.findByLabelText("Thinking effort")).toBeTruthy();
    expect(screen.queryByLabelText("Context size (tokens)")).toBeNull();
    fireEvent.change(screen.getByLabelText("Protocol"), { target: { value: "openai" } });
    expect(screen.getByLabelText("Context size (tokens)")).toBeTruthy();
    expect(await screen.findByLabelText("Thinking effort")).toBeTruthy();
  });

  it("has no compatibility or refusal-fallback setting", async () => {
    await open();
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    await screen.findByLabelText("Thinking effort");
    expect(screen.queryByLabelText(/compatib/i)).toBeNull();
    expect(screen.queryByLabelText(/fallback|refused/i)).toBeNull();
    // The one switch there is: whether the model takes images (ADR-0063).
    expect(screen.getAllByRole("checkbox").map((c) => c.getAttribute("aria-label") ?? c.id)).toHaveLength(1);
    expect((screen.getByRole("checkbox", { name: "Takes images" }) as HTMLInputElement).checked).toBe(false);
  });

  it("saves the image switch with the endpoint", async () => {
    const api = await open();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Claude" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://api.anthropic.com" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    fireEvent.click(screen.getByRole("checkbox", { name: "Takes images" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ vision: true }));
  });

  it("sends no output limit when the field is left empty", async () => {
    const api = await open();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Claude" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://api.anthropic.com" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ maxOutputTokens: null }));
  });

  it("saves the output limit of one answer typed into the field, on either protocol", async () => {
    const api = await open();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Claude" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://api.anthropic.com" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    fireEvent.change(screen.getByLabelText("Output limit per answer (tokens)"), { target: { value: "32000" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(api.save).toHaveBeenCalledWith(expect.objectContaining({ maxOutputTokens: 32000 }));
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
        contextTokens: 32768,
        key: { kind: "keep" },
      }),
    );
    const sent = vi.mocked(api.save).mock.calls[0]?.[0];
    expect(sent).not.toHaveProperty("compat");
    expect(sent).not.toHaveProperty("fallbacks");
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
    expect(alert.textContent).toContain("The address must include the full path");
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

describe("thinking effort follows the model (DESIGN.md 4.10.3)", () => {
  const editClaude = async (over: Partial<EndpointView>, efforts: EndpointsApi["efforts"]) => {
    const api = setup([view(over), lab()], { efforts });
    const claude = within(await screen.findByRole("listitem", { name: "Claude" }));
    fireEvent.click(claude.getByRole("button", { name: "Edit" }));
    return api;
  };
  const optionsOf = (select: HTMLElement) =>
    Array.from((select as HTMLSelectElement).options).map((o) => o.textContent);
  const save = async (api: EndpointsApi) => {
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    return vi.mocked(api.save).mock.calls[0]?.[0];
  };

  it("lists only the levels the model accepts, after the default", async () => {
    const efforts = vi.fn(async () => BEFORE_XHIGH);
    await editClaude({ model: "claude-opus-4-6" }, efforts);
    const select = await screen.findByLabelText("Thinking effort");
    expect(optionsOf(select)).toEqual(["Default (high)", "Low", "Medium", "High", "Maximum"]);
    expect(efforts).toHaveBeenCalledWith("claude-opus-4-6", "anthropic");
  });

  it("hides thinking effort when the model accepts none", async () => {
    const efforts = vi.fn(async (model: string) => (model === "claude-haiku-4-5" ? [] : ALL_EFFORTS));
    await editClaude({}, efforts);
    await screen.findByLabelText("Thinking effort");
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-haiku-4-5" } });
    await waitFor(() => expect(screen.queryByLabelText("Thinking effort")).toBeNull());
  });

  it("saves the default when the saved level is not one the model accepts", async () => {
    const api = await editClaude({ model: "claude-opus-4-6", effort: "xhigh" }, vi.fn(async () => BEFORE_XHIGH));
    const select = (await screen.findByLabelText("Thinking effort")) as HTMLSelectElement;
    expect(select.value).toBe("");
    expect(await save(api)).toMatchObject({ effort: null });
  });

  it("saves the default when the model accepts no level at all", async () => {
    const efforts = vi.fn(async () => []);
    const api = await editClaude({ model: "claude-haiku-4-5", effort: "high" }, efforts);
    await waitFor(() => expect(efforts).toHaveBeenCalledWith("claude-haiku-4-5", "anthropic"));
    await act(async () => {});
    expect(await save(api)).toMatchObject({ effort: null });
  });

  it("keeps a saved level the model accepts and sends a chosen one", async () => {
    const api = await editClaude({ effort: "max" }, vi.fn(async () => ALL_EFFORTS));
    const select = (await screen.findByLabelText("Thinking effort")) as HTMLSelectElement;
    expect(select.value).toBe("max");
    fireEvent.change(select, { target: { value: "low" } });
    expect(await save(api)).toMatchObject({ effort: "low" });
  });

  it("asks once typing pauses, about 300 ms later, and drops an answer for a name no longer in the field", async () => {
    const pending = new Map<string, (levels: string[]) => void>();
    const askedAt = new Map<string, number>();
    const efforts = vi.fn((model: string) => {
      askedAt.set(model, performance.now());
      if (model === "claude-opus-5-5") {
        return Promise.resolve(ALL_EFFORTS);
      }
      return new Promise<string[]>((resolve) => pending.set(model, resolve));
    });
    await editClaude({}, efforts);
    await screen.findByLabelText("Thinking effort");
    const model = screen.getByLabelText("Model");

    const typedAt = performance.now();
    fireEvent.change(model, { target: { value: "claude-o" } });
    fireEvent.change(model, { target: { value: "claude-opus-4-6" } });
    expect(efforts).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(pending.has("claude-opus-4-6")).toBe(true));
    expect(efforts.mock.calls.map(([name]) => name)).toEqual(["claude-opus-5-5", "claude-opus-4-6"]);
    expect((askedAt.get("claude-opus-4-6") ?? 0) - typedAt).toBeGreaterThanOrEqual(250);

    fireEvent.change(model, { target: { value: "claude-haiku-4-5" } });
    await waitFor(() => expect(pending.has("claude-haiku-4-5")).toBe(true));
    await act(async () => pending.get("claude-haiku-4-5")?.([]));
    expect(screen.queryByLabelText("Thinking effort")).toBeNull();
    // The answer for the earlier name arrives late and must not bring the field back.
    await act(async () => pending.get("claude-opus-4-6")?.(BEFORE_XHIGH));
    expect(screen.queryByLabelText("Thinking effort")).toBeNull();
  });

  it("asks about an OpenAI-compatible endpoint's model and shows the effort selector", async () => {
    const api = setup();
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Edit" }));
    await screen.findByLabelText("Context size (tokens)");
    expect(await screen.findByLabelText("Thinking effort")).toBeTruthy();
    expect(api.efforts).toHaveBeenCalledWith("qwen3", "openai");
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

  it("says only that the test connected, in the quiet text of the address line like a search service, and never shows what the model answered", async () => {
    const test = vi.fn(async (_id: string, on: (e: TestEvent) => void) => {
      on({ kind: "toolsProbed", tools: "no" });
      on({ kind: "text", text: "po" });
      on({ kind: "text", text: "ng" });
      on({ kind: "done", inputTokens: 5, outputTokens: 2, elapsedMs: 840 });
    });
    const api = setup([view(), lab()], { test });
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Test connection" }));
    // Like the search test, the time it took is said (maintainer 2026-11-25).
    const ok = await within(row("Lab vLLM")).findByText("Test connected in 840 ms.");
    expect(api.test).toHaveBeenCalledWith("lab", expect.any(Function));
    // The quiet green text of the search services (maintainer 2026-11-27), but on a line
    // of its own under model and address: after them it wrapped mid-sentence (2026-11-28).
    expect(ok.closest(".srx-ws__ds")).not.toBeNull();
    expect(ok.classList.contains("srx-ws__ok")).toBe(true);
    expect(ok.closest(".srx-ws__line")).not.toBeNull();
    expect(row("Lab vLLM").querySelector(".srx-ws__ds")?.textContent).not.toMatch(/·\s*Test connected/);
    expect(row("Lab vLLM").textContent).not.toMatch(/pong/);
    // What was learned about tools is still told.
    expect(within(row("Lab vLLM")).getByText(/does not call tools/)).toBeTruthy();
    await waitFor(() => expect(api.list).toHaveBeenCalledTimes(2));
  });

  it("says nothing about tools when the endpoint takes them, since that is the usual case (maintainer 2026-11-29)", async () => {
    const test = vi.fn(async (_id: string, on: (e: TestEvent) => void) => {
      on({ kind: "toolsProbed", tools: "yes" });
      on({ kind: "done", inputTokens: 5, outputTokens: 2, elapsedMs: 840 });
    });
    setup([view(), lab()], { test });
    const labRow = within(await screen.findByRole("listitem", { name: "Lab vLLM" }));
    fireEvent.click(labRow.getByRole("button", { name: "Test connection" }));
    await within(row("Lab vLLM")).findByText("Test connected in 840 ms.");
    expect(row("Lab vLLM").textContent).not.toMatch(/tools/i);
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
    await within(row("Lab vLLM")).findByRole("button", { name: "Testing" });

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
    const busy = await within(row("Lab vLLM")).findByRole("button", { name: "Testing" });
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

  it("says a 400 is the endpoint rejecting the request, with no setting to switch", async () => {
    const test = vi.fn(async () => Promise.reject({ code: "invalidRequest", message: "x" }));
    setup([view(), lab()], { test });
    const claude = within(await screen.findByRole("listitem", { name: "Claude" }));
    fireEvent.click(claude.getByRole("button", { name: "Test connection" }));
    const alert = await within(row("Claude")).findByRole("alert");
    expect(alert.textContent).toBe("The endpoint rejected the request");
  });
});
