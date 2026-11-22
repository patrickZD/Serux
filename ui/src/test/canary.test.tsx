import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "../App";
import { initI18n } from "../i18n";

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
  },
}));
vi.mock("../settings/storageApi", () => ({
  storageUsage: async () => ({ sessions: 0, bytes: 0, expiredSessions: 0, expiredBytes: 0 }),
  storageClean: async () => ({ removed: 0, freedBytes: 0, failed: [] }),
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
    await waitFor(() => expect(document.querySelector("input")).toBeNull());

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
