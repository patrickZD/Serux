import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { AiPanel } from "../ai/AiPanel";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { createFakeHistory, listItem } from "../ai/fakeHistory";
import { initI18n } from "../i18n";
import { Endpoints } from "../settings/Endpoints";
import { Search } from "../settings/Search";
import type { ProviderView, SearchApi } from "../settings/searchApi";
import type { EndpointsApi, EndpointView } from "../settings/endpointsApi";

// AC-50 (RL-03), window side (T43): a password typed for an SSH login must leave
// no trace in anything the window holds. The backend side is in
// `crates/serux-store/tests/canary.rs`.

const CANARY = "CANARY-t43-Pa55w0rd-8c2e";

const h = vi.hoisted(() => ({
  promptHandlers: [] as Array<(p: unknown) => void>,
  answered: [] as unknown[],
  settingsWrites: [] as unknown[],
  keymapWrites: [] as unknown[],
}));

vi.mock("../keys/api", () => ({
  getKeymap: async () => ({ bindings: [], problem: null }),
  setKeymap: async (list: unknown) => {
    h.keymapWrites.push(list);
    return list;
  },
}));
vi.mock("../settings/api", async (orig) => {
  const real = await orig<typeof import("../settings/api")>();
  return {
    ...real,
    getSettings: async () => ({ settings: real.DEFAULT_SETTINGS, problem: null, sessionsPath: "/h/sessions" }),
    setSettings: async (s: unknown) => {
      h.settingsWrites.push(s);
      return s;
    },
  };
});
vi.mock("../settings/endpointsApi", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../settings/endpointsApi")>()),
  // The real commands need Tauri, which a test window does not have.
  liveEndpointsApi: {
    list: async () => ({ endpoints: [], default: null, problem: null }),
    save: async () => {
      throw new Error("not used in this test");
    },
    remove: async () => undefined,
    setDefault: async () => undefined,
    test: async () => undefined,
    efforts: async () => [],
  },
}));
vi.mock("../settings/storageApi", () => ({
  storageUsage: async () => ({
    sessions: 0,
    bytes: 0,
    expiredSessions: 0,
    expiredBytes: 0,
    conversations: 0,
    conversationBytes: 0,
    expiredConversations: 0,
    expiredConversationBytes: 0,
  }),
  storageClean: async () => ({
    removed: 0,
    freedBytes: 0,
    failed: [],
    removedConversations: 0,
    freedConversationBytes: 0,
  }),
}));
vi.mock("../shell/windowApi", () => ({
  tauriWindow: {
    minimize: async () => {},
    toggleMaximize: async () => {},
    close: async () => {},
    isMaximized: async () => false,
    onResized: async () => () => {},
    onCloseRequested: async () => () => {},
    startDragging: async () => {},
    startResizeDragging: async () => {},
  },
}));
vi.mock("../shell/recent", () => ({ listRecent: async () => [] }));
vi.mock("../shell/api", () => ({ listSessions: async () => [] }));
vi.mock("../export/api", () => ({
  exportApi: { list: async () => [], textLog: async () => null, sessionDir: async () => null },
  recordApi: { list: async () => [], search: async () => ({ hits: [], truncated: false }), window: async () => [] },
}));
vi.mock("../device/api", async (orig) => {
  const real = await orig<typeof import("../device/api")>();
  return {
    ...real,
    getCatalog: async () => ({ devices: [], tags: [], modelSuggestions: [], softwareVersionSuggestions: [] }),
  };
});
vi.mock("../ssh/api", async (orig) => {
  const real = await orig<typeof import("../ssh/api")>();
  return {
    ...real,
    onConnectionState: () => Promise.resolve(() => {}),
    onPrompt: (handler: (p: unknown) => void) => {
      h.promptHandlers.push(handler);
      return Promise.resolve(() => {});
    },
    answerPrompt: async (a: unknown) => {
      h.answered.push(a);
    },
    openSsh: vi.fn(),
  };
});

const logged: string[] = [];

beforeEach(async () => {
  Element.prototype.scrollIntoView = vi.fn();
  localStorage.clear();
  sessionStorage.clear();
  localStorage.setItem("serux.language", "en");
  localStorage.setItem("serux.theme", "dark");
  await initI18n({ navigatorLanguages: ["en-US"] });
  h.promptHandlers = [];
  h.answered = [];
  h.settingsWrites = [];
  h.keymapWrites = [];
  logged.length = 0;
  for (const level of ["log", "info", "warn", "error", "debug"] as const) {
    vi.spyOn(console, level).mockImplementation((...args: unknown[]) => {
      logged.push(args.map((a) => (typeof a === "string" ? a : JSON.stringify(a))).join(" "));
    });
  }
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

/** Every spelling a string could take in text. */
const spellings = () => {
  const bytes = new TextEncoder().encode(CANARY);
  const hex = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
  return [CANARY, CANARY.toLowerCase(), btoa(CANARY), hex, hex.toUpperCase(), encodeURIComponent(CANARY)];
};

/**
 * Everything the window holds, as one string: the page markup, the value of
 * every field (which markup does not carry), both storages, what was written to
 * the settings and key files, and what was logged.
 */
function snapshot(): string {
  const fields = [...document.querySelectorAll("input, textarea")].map((el) => (el as HTMLInputElement).value);
  const stores = [localStorage, sessionStorage].map((s) =>
    JSON.stringify(Object.fromEntries(Object.keys(s).map((k) => [k, s.getItem(k)]))),
  );
  return JSON.stringify({
    html: document.documentElement.outerHTML,
    fields,
    stores,
    settings: h.settingsWrites,
    keymap: h.keymapWrites,
    logged,
  });
}

const hits = (text: string) => spellings().filter((s) => text.includes(s));

async function askForPassword() {
  render(<App />);
  await waitFor(() => expect(h.promptHandlers.length).toBeGreaterThan(0));
  act(() =>
    h.promptHandlers.forEach((fn) =>
      fn({ kind: "secret", promptId: "p-canary", connectionId: "ssh:thor-a", label: "password" }),
    ),
  );
  return document.querySelector('input[type="password"]') as HTMLInputElement;
}

describe("the canary password in the window (AC-50)", () => {
  it("is found by the snapshot while it is in the field, so a zero count later means something", async () => {
    const field = await askForPassword();

    fireEvent.change(field, { target: { value: CANARY } });

    expect(hits(snapshot())).toContain(CANARY);
  });

  it("is in no part of the window once it was sent", async () => {
    const field = await askForPassword();
    fireEvent.change(field, { target: { value: CANARY } });

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    await waitFor(() => expect(document.querySelector('input[type="password"]')).toBeNull());

    expect(hits(snapshot())).toEqual([]);
    // The page itself is not empty: the window is really there.
    expect(snapshot()).toContain("Serux");
  });

  it("went to the backend exactly once, as the answer to the question and nowhere else", async () => {
    const field = await askForPassword();
    fireEvent.change(field, { target: { value: CANARY } });

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));

    await waitFor(() => expect(h.answered).toEqual([{ promptId: "p-canary", secret: CANARY }]));
  });

  it("is not kept when the secret is shown as text and then sent", async () => {
    const field = await askForPassword();
    fireEvent.change(field, { target: { value: CANARY } });
    fireEvent.click(screen.getByRole("button", { name: "Show" }));

    fireEvent.click(screen.getByRole("button", { name: "Connect" }));
    // The secret field is shown as text now; the welcome page's checkbox is not it.
    await waitFor(() => expect(document.querySelector('input[type="text"], input[type="password"]')).toBeNull());

    expect(hits(snapshot())).toEqual([]);
  });

  it("is not kept when the question is cancelled after typing", async () => {
    const field = await askForPassword();
    fireEvent.change(field, { target: { value: CANARY } });

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(document.querySelector('input[type="password"]')).toBeNull());

    expect(hits(snapshot())).toEqual([]);
    expect(h.answered).toEqual([{ promptId: "p-canary", cancel: true }]);
  });

  it("is not kept when Escape cancels the question", async () => {
    const field = await askForPassword();
    fireEvent.change(field, { target: { value: CANARY } });

    fireEvent.keyDown(field, { key: "Escape" });
    await waitFor(() => expect(document.querySelector('input[type="password"]')).toBeNull());

    expect(hits(snapshot())).toEqual([]);
  });
});

// AC-91 to AC-99 (RL-03), window side (T81): text a person typed into the chat box
// or the history search must not stay anywhere the window holds once it was sent
// or the view was left. The backend side is in `src-tauri/src/conversation_e2e.rs`
// and `crates/serux-store/tests/canary.rs`.
describe("the canary in the chat box and the history search (AC-91 to AC-99)", () => {
  const CHAT_CANARY = "CANARY-t81-Tok3n-5d1f";
  const found = (text: string) => text.includes(CHAT_CANARY) || text.includes(btoa(CHAT_CANARY));

  function mountPanel() {
    const api = createFakeAi(blankSnapshot({ conversation: "open-one" }));
    const history = createFakeHistory([listItem({ id: "old-one", title: "older chat" })]);
    render(
      <AiPanel
        api={api}
        history={history}
        device={null}
        connectionOpen={false}
        endpointsVersion={0}
        collapsed={false}
        onToggle={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    return { api, history };
  }

  it("is found while it is in the box, so a zero count later means something", async () => {
    mountPanel();
    fireEvent.change(await screen.findByRole("textbox"), { target: { value: CHAT_CANARY } });

    expect(found(snapshot())).toBe(true);
  });

  it("is not kept by the window once the message was sent", async () => {
    const { api } = mountPanel();
    fireEvent.change(await screen.findByRole("textbox"), { target: { value: CHAT_CANARY } });

    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });

    await waitFor(() => expect(api.calls).toEqual([`send:${CHAT_CANARY}`]));
    await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe(""));
    expect(found(snapshot())).toBe(false);
  });

  it("is not kept by the history search after the view is left", async () => {
    const { history } = mountPanel();
    await screen.findByRole("textbox");
    fireEvent.click(screen.getByRole("button", { name: "Conversation history" }));
    fireEvent.change(await screen.findByRole("searchbox"), { target: { value: CHAT_CANARY } });
    await waitFor(() => expect(history.queries.at(-1)?.query).toBe(CHAT_CANARY));

    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });

    await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
    expect(found(snapshot())).toBe(false);
  });

  it("is not kept when it was typed after /resume and the history was left", async () => {
    mountPanel();
    fireEvent.change(await screen.findByRole("textbox"), { target: { value: `/resume ${CHAT_CANARY}` } });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    fireEvent.keyDown(await screen.findByRole("searchbox"), { key: "Escape" });

    await waitFor(() => expect(screen.queryByRole("searchbox")).toBeNull());
    expect(found(snapshot())).toBe(false);
  });
});

// AC-65 (RL-03), window side (T67): an endpoint key typed into the settings form
// is held by the form until Save or Cancel and by nothing else. The backend side
// is `src-tauri/src/ai_canary.rs` and `crates/serux-store/tests/canary.rs`.
describe("the canary endpoint key in the settings form (AC-65)", () => {
  const KEY = "CANARY-t67-K3y-91ab-7d40";
  const keyHits = (text: string) => {
    const bytes = new TextEncoder().encode(KEY);
    const hex = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
    const all = [KEY, KEY.toLowerCase(), btoa(KEY), hex, hex.toUpperCase(), encodeURIComponent(KEY)];
    return all.filter((x) => text.includes(x));
  };
  const saved: EndpointView = {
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
  };

  async function typeKey() {
    const api: EndpointsApi = {
      list: vi.fn(async () => ({ endpoints: [], default: null, problem: null })),
      save: vi.fn(async () => saved),
      remove: vi.fn(async () => undefined),
      setDefault: vi.fn(async () => undefined),
      test: vi.fn(async () => undefined),
      efforts: vi.fn(async () => ["low", "medium", "high", "xhigh", "max"]),
    };
    render(<Endpoints api={api} />);
    fireEvent.click(await screen.findByRole("button", { name: "Add endpoint" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "My Claude" } });
    fireEvent.change(screen.getByLabelText("Address"), { target: { value: "https://api.anthropic.com" } });
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-opus-5-5" } });
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: KEY } });
    return api;
  }

  it("is found by the snapshot while it is in the field, so a zero count later means something", async () => {
    await typeKey();

    expect(keyHits(snapshot())).toContain(KEY);
  });

  it("is in no part of the window once the endpoint was saved, and went to the backend once", async () => {
    const api = await typeKey();

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    expect(keyHits(snapshot())).toEqual([]);
    expect(api.save).toHaveBeenCalledTimes(1);
    expect(JSON.stringify((api.save as ReturnType<typeof vi.fn>).mock.calls[0])).toContain(KEY);
    expect(snapshot()).toContain("Add endpoint");
  });

  it("is in no part of the window once the form was cancelled", async () => {
    const api = await typeKey();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    expect(keyHits(snapshot())).toEqual([]);
    expect(api.save).not.toHaveBeenCalled();
  });
});

// AC-115 (RL-03), window side (T93): a search service key typed into the settings
// form is held by the form until Save or Cancel and by nothing else. The backend
// side is `src-tauri/src/web_e2e.rs` and `crates/serux-store/tests/canary.rs`.
describe("the canary search service key in the settings form (AC-115)", () => {
  const KEY = "CANARY-t93-S3arch-4e0c-b6a1";
  const keyHits = (text: string) => {
    const bytes = new TextEncoder().encode(KEY);
    const hex = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
    const all = [KEY, KEY.toLowerCase(), btoa(KEY), hex, hex.toUpperCase(), encodeURIComponent(KEY)];
    return all.filter((x) => text.includes(x));
  };
  const saved: ProviderView = {
    id: "brave",
    name: "Brave",
    kind: "brave",
    baseUrl: null,
    hasKey: true,
    enabled: true,
  };

  async function typeKey() {
    const api: SearchApi = {
      list: vi.fn(async () => ({ providers: [], allowedDomains: [], allowPrivateHosts: [], proxy: null, problem: null })),
      save: vi.fn(async () => saved),
      remove: vi.fn(async () => undefined),
      setEnabled: vi.fn(async () => saved),
      setDomains: vi.fn(async (d) => d),
      setPrivateHosts: vi.fn(async (h) => h),
      setProxy: async (p: string) => (p === "" ? null : p),
      test: vi.fn(async () => ({ status: "ok" as const, ms: 1, count: 0 })),
    };
    render(<Search api={api} />);
    fireEvent.click(await screen.findByRole("button", { name: "Add search service" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Brave" } });
    fireEvent.change(screen.getByLabelText("Type"), { target: { value: "brave" } });
    fireEvent.change(screen.getByLabelText("Key"), { target: { value: KEY } });
    return api;
  }

  it("is found by the snapshot while it is in the field, so a zero count later means something", async () => {
    await typeKey();

    expect(keyHits(snapshot())).toContain(KEY);
  });

  it("is in no part of the window once the service was saved, and went to the backend once", async () => {
    const api = await typeKey();

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    expect(keyHits(snapshot())).toEqual([]);
    expect(api.save).toHaveBeenCalledTimes(1);
    expect(JSON.stringify((api.save as ReturnType<typeof vi.fn>).mock.calls[0])).toContain(KEY);
    expect(snapshot()).toContain("Add search service");
  });

  it("is in no part of the window once the form was cancelled", async () => {
    const api = await typeKey();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByLabelText("Name")).toBeNull());

    expect(keyHits(snapshot())).toEqual([]);
    expect(api.save).not.toHaveBeenCalled();
  });

  it("is not in the window when the list is shown with a saved key, only that one is saved", async () => {
    const api: SearchApi = {
      list: vi.fn(async () => ({ providers: [saved], allowedDomains: [], allowPrivateHosts: [], proxy: null, problem: null })),
      save: vi.fn(),
      remove: vi.fn(),
      setEnabled: vi.fn(),
      setDomains: vi.fn(),
      setPrivateHosts: vi.fn(),
      setProxy: async (p: string) => (p === "" ? null : p),
      test: vi.fn(),
    };
    render(<Search api={api} />);
    await screen.findByText("Key saved");

    expect(keyHits(snapshot())).toEqual([]);
  });
});
