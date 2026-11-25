import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { Search } from "./Search";
import type { ProviderView, SearchApi, SearchList, TestResult } from "./searchApi";

const KEY = "CANARY-search-key-5b7e";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const brave = (over: Partial<ProviderView> = {}): ProviderView => ({
  id: "brave",
  name: "Brave",
  kind: "brave",
  baseUrl: null,
  hasKey: true,
  enabled: true,
  ...over,
});

const lab = (over: Partial<ProviderView> = {}): ProviderView => ({
  id: "lab",
  name: "Lab SearXNG",
  kind: "searxng",
  baseUrl: "https://lab.example.test",
  hasKey: false,
  enabled: false,
  ...over,
});

const listOf = (providers: ProviderView[], over: Partial<SearchList> = {}): SearchList => ({
  providers,
  allowedDomains: [],
  allowPrivateHosts: [],
  problem: null,
  ...over,
});

const setup = (list: SearchList = listOf([brave(), lab()]), over: Partial<SearchApi> = {}) => {
  const api: SearchApi = {
    list: vi.fn(async () => list),
    save: vi.fn(async () => brave()),
    remove: vi.fn(async () => undefined),
    setEnabled: vi.fn(async () => brave()),
    setDomains: vi.fn(async (d) => d),
    setPrivateHosts: vi.fn(async (h) => h),
    test: vi.fn(async (): Promise<TestResult> => ({ status: "ok", ms: 120, count: 3 })),
    ...over,
  };
  render(<Search api={api} />);
  return api;
};

describe("Search section", () => {
  it("says there is none yet and offers to add one", async () => {
    setup(listOf([]));
    expect(await screen.findByText(/No search service yet/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add search service" })).toBeTruthy();
  });

  it("lists each service with its type, whether a key is saved and whether it is on", async () => {
    setup();
    const braveRow = within(await screen.findByRole("listitem", { name: "Brave" }));
    expect(braveRow.getByText("Key saved")).toBeTruthy();
    expect(braveRow.getAllByText("Enabled").length).toBeGreaterThan(0);
    const labRow = within(screen.getByRole("listitem", { name: "Lab SearXNG" }));
    expect(labRow.getByText("No key")).toBeTruthy();
    expect(labRow.getByText("Disabled")).toBeTruthy();
  });

  it("switches a service on and off with a checkbox that names it", async () => {
    const api = setup();
    const box = await screen.findByRole("checkbox", { name: "Enable Lab SearXNG" });
    fireEvent.click(box);
    await waitFor(() => expect(api.setEnabled).toHaveBeenCalledWith("lab", true));
  });

  it("sends a typed key once, with Save, and never shows a saved one", async () => {
    const api = setup(listOf([]));
    fireEvent.click(await screen.findByRole("button", { name: "Add search service" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Brave" } });
    fireEvent.change(screen.getByLabelText("Type"), { target: { value: "brave" } });
    const key = screen.getByLabelText("Key") as HTMLInputElement;
    expect(key.type).toBe("password");
    fireEvent.change(key, { target: { value: KEY } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.save).toHaveBeenCalled());
    const sent = vi.mocked(api.save).mock.calls[0]?.[0];
    expect(sent).toMatchObject({ id: null, name: "Brave", kind: "brave", baseUrl: null });
    expect(sent?.key).toEqual({ kind: "set", value: KEY });
    await waitFor(() => expect(screen.queryByLabelText("Key")).toBeNull());
    expect(document.body.textContent).not.toContain(KEY);
  });

  it("shows only that a key is saved when editing, and leaves it alone unless told", async () => {
    const api = setup();
    fireEvent.click(within(await screen.findByRole("listitem", { name: "Brave" })).getByRole("button", { name: "Edit" }));
    expect(screen.queryByDisplayValue(KEY)).toBeNull();
    expect(screen.getByText("Key saved")).toBeTruthy();
    expect(screen.getByLabelText("Type")).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(vi.mocked(api.save).mock.calls[0]?.[0].key).toEqual({ kind: "keep" });
    expect(vi.mocked(api.save).mock.calls[0]?.[0].id).toBe("brave");
  });

  it("takes an address for a self-hosted service only", async () => {
    setup(listOf([]));
    fireEvent.click(await screen.findByRole("button", { name: "Add search service" }));
    expect(screen.getByLabelText("Address")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Type"), { target: { value: "deepseek" } });
    expect(screen.queryByLabelText("Address")).toBeNull();
    expect(screen.getByText("api.deepseek.com")).toBeTruthy();
  });

  it("does not carry an address typed for a self-hosted service over to a hosted one", async () => {
    const api = setup(listOf([]));
    fireEvent.click(await screen.findByRole("button", { name: "Add search service" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Search" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://lab.example.test" } });
    fireEvent.change(screen.getByLabelText("Type"), { target: { value: "deepseek" } });
    fireEvent.change(screen.getByLabelText("Key"), { target: { value: KEY } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(api.save).toHaveBeenCalled());
    expect(vi.mocked(api.save).mock.calls[0]?.[0]).toMatchObject({ kind: "deepseek", baseUrl: null });
  });

  it("says why a save was refused in its own words, not the backend's sentence", async () => {
    const message = 'service "x": base_url must be https://host, or http:// on loopback';
    setup(listOf([]), {
      save: vi.fn(async () => {
        throw { code: "invalid", message };
      }),
    });
    fireEvent.click(await screen.findByRole("button", { name: "Add search service" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Lab" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("Not saved");
    expect(alert.textContent).toContain("the address must be https://");
    expect(alert.textContent).not.toContain("loopback");
  });

  it("tests a connection and shows the status, the time and the count only", async () => {
    const api = setup();
    fireEvent.click(within(await screen.findByRole("listitem", { name: "Brave" })).getByRole("button", { name: "Test connection" }));
    expect(await screen.findByText("Reachable. 120 ms, 3 results.")).toBeTruthy();
    expect(api.test).toHaveBeenCalledWith("brave");
  });

  it("names what went wrong with a test without any detail", async () => {
    setup(listOf([brave()]), { test: vi.fn(async (): Promise<TestResult> => ({ status: "auth", ms: 40, count: 0 })) });
    fireEvent.click(await screen.findByRole("button", { name: "Test connection" }));
    expect((await screen.findByRole("alert")).textContent).toBe("The service refused the key.");
  });

  it("asks before deleting and only deletes after the second yes", async () => {
    const api = setup();
    const braveRow = within(await screen.findByRole("listitem", { name: "Brave" }));
    fireEvent.click(braveRow.getByRole("button", { name: "Delete" }));
    expect(api.remove).not.toHaveBeenCalled();
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Keep" }));
    expect(api.remove).not.toHaveBeenCalled();
    fireEvent.click(braveRow.getByRole("button", { name: "Delete" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(api.remove).toHaveBeenCalledWith("brave"));
  });

  it("adds and removes allowed domains by sending the whole list", async () => {
    const api = setup(listOf([], { allowedDomains: ["docs.kernel.org"] }));
    expect(await screen.findByText("docs.kernel.org")).toBeTruthy();
    const field = screen.getAllByLabelText("Allowed domains").find((e) => e.tagName === "INPUT") as HTMLInputElement;
    fireEvent.change(field, { target: { value: "www.rust-lang.org" } });
    fireEvent.click(screen.getByRole("button", { name: "Add domain" }));
    await waitFor(() => expect(api.setDomains).toHaveBeenCalledWith(["docs.kernel.org", "www.rust-lang.org"]));
    fireEvent.click(screen.getByRole("button", { name: "Remove docs.kernel.org" }));
    await waitFor(() => expect(api.setDomains).toHaveBeenLastCalledWith([]));
  });

  // Prove-It: pasting a whole address was refused by the backend, the field was
  // emptied, and the reason showed only at the top of the page: it looked as if
  // the button did nothing.
  describe("a domain the backend refuses", () => {
    const refuse = (list: string[]) =>
      Promise.reject({ code: "invalid", message: `allowed_domains: ${JSON.stringify(list[list.length - 1])} is not accepted` });

    it("says why next to the field, keeps what was typed and does not list it", async () => {
      const api = setup(listOf([], { allowedDomains: ["docs.kernel.org"] }), { setDomains: vi.fn(refuse) });
      await screen.findByText("docs.kernel.org");
      const field = screen.getAllByLabelText("Allowed domains").find((e) => e.tagName === "INPUT") as HTMLInputElement;
      fireEvent.change(field, { target: { value: "https://docs.example.com/guide" } });

      fireEvent.click(screen.getByRole("button", { name: "Add domain" }));

      await waitFor(() => expect(api.setDomains).toHaveBeenCalled());
      const alert = await screen.findByRole("alert");
      expect(alert.textContent).toContain("domain");
      expect(field.value).toBe("https://docs.example.com/guide");
      expect(screen.queryByText("https://docs.example.com/guide", { selector: "span" })).toBeNull();
    });

    it("takes the message away once an entry is accepted", async () => {
      const setDomains = vi.fn().mockImplementationOnce(refuse).mockImplementation(async (d: string[]) => d);
      setup(listOf([]), { setDomains });
      await screen.findByText(/No search service yet/);
      const field = screen.getAllByLabelText("Allowed domains").find((e) => e.tagName === "INPUT") as HTMLInputElement;
      fireEvent.change(field, { target: { value: "https://bad.example.com/x" } });
      fireEvent.click(screen.getByRole("button", { name: "Add domain" }));
      await screen.findByRole("alert");

      fireEvent.change(field, { target: { value: "good.example.com" } });
      fireEvent.click(screen.getByRole("button", { name: "Add domain" }));

      await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
      expect(field.value).toBe("");
    });
  });

  it("does not offer to add an empty entry", async () => {
    const api = setup(listOf([]));
    await screen.findByText(/No search service yet/);
    const add = screen.getByRole("button", { name: "Add domain" }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);

    fireEvent.click(add);
    expect(api.setDomains).not.toHaveBeenCalled();

    const field = screen.getAllByLabelText("Allowed domains").find((e) => e.tagName === "INPUT") as HTMLInputElement;
    fireEvent.change(field, { target: { value: "  " } });
    expect(add.disabled).toBe(true);
    fireEvent.change(field, { target: { value: "docs.example.com" } });
    expect(add.disabled).toBe(false);
  });

  it("keeps the private addresses under an advanced heading with the risk written next to them", async () => {
    const api = setup(listOf([], { allowPrivateHosts: ["10.0.0.5:8080"] }));
    const summary = await screen.findByText("Private addresses the AI may reach (advanced)");
    expect(summary.closest("details")).not.toBeNull();
    expect(screen.getByText(/Only for a service or page on your own network/)).toBeTruthy();
    const field = screen
      .getAllByLabelText("Allowed private addresses")
      .find((e) => e.tagName === "INPUT") as HTMLInputElement;
    fireEvent.change(field, { target: { value: "192.168.1.20:8080" } });
    fireEvent.click(screen.getByRole("button", { name: "Add address" }));
    await waitFor(() => expect(api.setPrivateHosts).toHaveBeenCalledWith(["10.0.0.5:8080", "192.168.1.20:8080"]));
  });

  it("says the settings file cannot be read and does not show its text", async () => {
    setup(listOf([], { problem: "search.toml: surprise is not a key" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("cannot be read");
    expect(alert.textContent).not.toContain("surprise");
  });
});
