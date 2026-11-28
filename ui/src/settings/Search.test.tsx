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
  proxy: null,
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
    setProxy: vi.fn(async (p) => (p === "" ? null : p)),
    test: vi.fn(async (): Promise<TestResult> => ({ status: "ok", ms: 120 })),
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

  it("lists each service with whether it is on and whether a key is saved, as figure 14's pills", async () => {
    setup();
    const braveRow = within(await screen.findByRole("listitem", { name: "Brave" }));
    expect(braveRow.getByText("Key saved").className).toContain("srx-ws__pill--ok");
    expect(braveRow.getByText("Enabled").className).toContain("srx-ws__pill--ok");
    const labRow = within(screen.getByRole("listitem", { name: "Lab SearXNG" }));
    // A self-hosted service may need no key: that is not a warning.
    expect(labRow.getByText("No key needed").className).not.toContain("srx-ws__pill--warn");
    expect(labRow.getByText("Disabled").className).not.toContain("srx-ws__pill--ok");
  });

  it("warns when a hosted service has no key saved", async () => {
    setup(listOf([{ ...brave(), hasKey: false, enabled: false }]));
    const row = within(await screen.findByRole("listitem", { name: "Brave" }));
    expect(row.getByText("No key saved").className).toContain("srx-ws__pill--warn");
  });

  it("writes each service's address under its name: the fixed one, or the one typed", async () => {
    setup();
    const braveRow = within(await screen.findByRole("listitem", { name: "Brave" }));
    expect(braveRow.getByText("api.search.brave.com").className).toContain("srx-ws__addr");
  });

  it("switches a service on and off with a switch that names it (figure 14)", async () => {
    const api = setup();
    const toggle = await screen.findByRole("switch", { name: "Enable Lab SearXNG" });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    fireEvent.click(toggle);
    await waitFor(() => expect(api.setEnabled).toHaveBeenCalledWith("lab", true));
  });

  it("draws Add search service as the page's primary button", async () => {
    setup(listOf([]));
    const add = await screen.findByRole("button", { name: "Add search service" });
    expect(add.className).toContain("srx-ws__btn--pri");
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

  it("tests a connection and shows the status and the time only, not how many results", async () => {
    const api = setup();
    fireEvent.click(within(await screen.findByRole("listitem", { name: "Brave" })).getByRole("button", { name: "Test connection" }));
    const ok = await screen.findByText("Reachable. 120 ms.");
    // Figure 14 writes the result on the address line, after the address.
    expect(ok.closest(".srx-ws__ds")).not.toBeNull();
    expect(api.test).toHaveBeenCalledWith("brave");
  });

  it("names what went wrong with a test without any detail", async () => {
    setup(listOf([brave()]), { test: vi.fn(async (): Promise<TestResult> => ({ status: "auth", ms: 40 })) });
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

  it("shows the allowed domains as chips with their remove cross inside, and the add field as one more chip", async () => {
    setup(listOf([], { allowedDomains: ["docs.kernel.org", "man7.org"] }));
    const chip = (await screen.findByText("docs.kernel.org")).closest(".srx-ws__chip");
    expect(chip).not.toBeNull();
    expect(chip?.querySelector("button[aria-label='Remove docs.kernel.org']")).not.toBeNull();
    const field = screen.getAllByLabelText("Allowed domains").find((e) => e.tagName === "INPUT");
    expect(field?.closest(".srx-ws__chip--add")).not.toBeNull();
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
    expect(screen.getByText(/lets the AI read pages on your internal network/)).toBeTruthy();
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

  describe("proxy", () => {
    const field = () => screen.getByRole("textbox", { name: "Proxy address" });

    it("draws the proxy as a heading and one field between the add button and the domains, with no explanation", async () => {
      setup(listOf([brave()], { proxy: "http://127.0.0.1:7890" }));
      await screen.findByText("Brave");

      expect(screen.getByRole("heading", { name: "Proxy" })).toBeTruthy();
      await waitFor(() => expect((field() as HTMLInputElement).value).toBe("http://127.0.0.1:7890"));
      const add = screen.getByRole("button", { name: "Add search service" });
      const domains = screen.getByRole("heading", { name: "Website allowlist" });
      expect(add.compareDocumentPosition(field()) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(field().compareDocumentPosition(domains) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(screen.queryByText(/HTTP proxy only/i)).toBeNull();
    });

    it("shows the example as the placeholder when none is set", async () => {
      setup();
      await screen.findByText("Brave");

      expect((field() as HTMLInputElement).value).toBe("");
      expect(field().getAttribute("placeholder")).toBe("http://127.0.0.1:7890");
    });

    it("saves what was typed on Enter and on leaving the field, and only when it changed", async () => {
      const api = setup();
      await screen.findByText("Brave");

      fireEvent.change(field(), { target: { value: "http://127.0.0.1:7890" } });
      fireEvent.keyDown(field(), { key: "Enter" });
      await waitFor(() => expect(api.setProxy).toHaveBeenCalledWith("http://127.0.0.1:7890"));

      fireEvent.change(field(), { target: { value: "http://127.0.0.1:1080" } });
      fireEvent.blur(field());
      await waitFor(() => expect(api.setProxy).toHaveBeenCalledWith("http://127.0.0.1:1080"));
      const calls = vi.mocked(api.setProxy).mock.calls.length;

      fireEvent.blur(field());
      expect(vi.mocked(api.setProxy).mock.calls.length).toBe(calls);
    });

    it("clears the proxy when the field is emptied", async () => {
      const api = setup(listOf([brave()], { proxy: "http://127.0.0.1:7890" }));
      // The field takes the saved proxy in an effect after the list renders. Emptying it
      // before that is no change at all, and nothing is saved: wait for the value first.
      await waitFor(() => expect((field() as HTMLInputElement).value).toBe("http://127.0.0.1:7890"));

      fireEvent.change(field(), { target: { value: "" } });
      fireEvent.blur(field());

      await waitFor(() => expect(api.setProxy).toHaveBeenCalledWith(""));
    });

    it("keeps what was typed and says why when the proxy is refused", async () => {
      const refused = Object.assign(new Error("x"), {
        code: "invalid",
        message: "proxy must look like http://host:port, with no path or user info",
      });
      const api = setup(listOf([brave()]), { setProxy: vi.fn(async () => Promise.reject(refused)) });
      await screen.findByText("Brave");

      fireEvent.change(field(), { target: { value: "socks5://127.0.0.1:1080" } });
      fireEvent.keyDown(field(), { key: "Enter" });

      const alert = await screen.findByText(/the proxy must look like http:\/\/host:port/);
      expect(alert.getAttribute("role")).toBe("alert");
      expect((field() as HTMLInputElement).value).toBe("socks5://127.0.0.1:1080");
      expect(api.setProxy).toHaveBeenCalledTimes(1);
    });
  });
});
