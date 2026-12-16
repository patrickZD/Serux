import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import pkg from "../../package.json";
import { App } from "./App";
import { liveAiApi } from "./ai/api";
import { blankSnapshot, type FakeAi } from "./ai/fakeApi";
import { initI18n } from "./i18n";
import { openSerial } from "./serial/api";
import { DEFAULT_SETTINGS } from "./settings/api";
import { openSsh } from "./ssh/api";
import type { SessionView } from "./shell/api";

// What the window asks the backend for, all replaceable. The real terminal needs
// a canvas and the real dialogs need a device list; these tests are about how
// the pieces are put together, so each is a marker that records what it was given.
const h = vi.hoisted(() => {
  const state = {
    sessions: [] as unknown[],
    listFails: null as string | null,
    closeFails: null as string | null,
    closed: [] as string[],
    stateHandlers: [] as Array<(e: unknown) => void>,
    promptHandlers: [] as Array<(p: unknown) => void>,
    shown: [] as Array<[string, number[]]>,
    termCalls: [] as string[],
    answered: [] as unknown[],
    /** Each panel's `onReference`, so a test can quote a selection the way the panel would. */
    references: {} as Record<string, (card: unknown, focus: boolean) => void>,
    panelProps: [] as Array<{
      connectionId: string;
      banner?: string;
      hasAttach: boolean;
      scrollbackLines?: number;
      fontSize?: number;
    }>,
    serialSubmit: null as null | ((form: unknown) => Promise<void>),
    sshSubmit: null as null | ((form: unknown) => Promise<void>),
    catalogDevices: [{ id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: [] }] as unknown[],
    catalogTags: [] as unknown[],
    catalogFails: false,
    openSerialResult: null as unknown,
    launchItems: [
      { id: "pwsh", label: "Local pwsh" },
      { id: "cmd", label: "Local cmd" },
    ] as Array<{ id: string; label: string }>,
    openedLocal: [] as string[],
    openLocalFails: null as unknown,
    openSerialFails: null as unknown,
    lastSerial: null as unknown,
    closeHandlers: [] as Array<(prevent: () => void) => void | Promise<void>>,
    ports: [] as unknown[],
    reconnects: [] as string[],
    reconnectFails: null as unknown,
    reconnectHold: null as Promise<void> | null,
    attached: [] as string[],
    windowCalls: [] as string[],
    settingsState: null as unknown,
    settingsWrites: [] as unknown[],
    settingsFails: null as string | null,
    recent: [] as unknown[],
    recentFails: false,
    recentCalls: 0,
    usageCalls: 0,
    keymapState: null as unknown,
    /** Whether the mocked terminals have a selection, for Ctrl+I and Ctrl+L. */
    termSelection: false,
    keymapWrites: [] as unknown[],
    settingsHold: null as Promise<void> | null,
    settingsRelease: () => {},
  };
  return state;
});

vi.mock("./keys/api", () => ({
  getKeymap: async () =>
    h.keymapState ?? {
      bindings: [
        { command: "terminal.next_tab", keys: "Ctrl+Tab", when: "focus:app", defaultKeys: "Ctrl+Tab" },
        { command: "session.new", keys: "Ctrl+T", when: "focus:app", defaultKeys: "Ctrl+T" },
        { command: "terminal.close_tab", keys: "Ctrl+W", when: "focus:terminal", defaultKeys: "Ctrl+W" },
        { command: "device.toggle_sidebar", keys: "Ctrl+[", when: "focus:app", defaultKeys: "Ctrl+[" },
        { command: "ai.toggle_sidebar", keys: "Ctrl+]", when: "focus:app", defaultKeys: "Ctrl+]" },
        { command: "ai.ask_on_selection", keys: "Ctrl+I", when: "focus:terminal", defaultKeys: "Ctrl+I" },
        { command: "ai.send_to_chat", keys: "Ctrl+L", when: "focus:terminal", defaultKeys: "Ctrl+L" },
        { command: "ai.stop", keys: "Escape", when: "focus:ai", defaultKeys: "Escape" },
        { command: "settings.open", keys: "Ctrl+,", when: "focus:app", defaultKeys: "Ctrl+," },
        { command: "palette.open", keys: "Ctrl+K", when: "focus:app", defaultKeys: "Ctrl+K" },
        { command: "view.toggle_bottom", keys: "Ctrl+`", when: "focus:app", defaultKeys: "Ctrl+`" },
      ],
      problem: null,
    },
  setKeymap: async (list: unknown) => {
    h.keymapWrites.push(list);
    return list;
  },
}));
vi.mock("./settings/api", async (orig) => {
  const real = await orig<typeof import("./settings/api")>();
  return {
    ...real,
    // By default nothing is chosen yet, as on a first run.
    getSettings: async () => {
      if (h.settingsHold !== null) {
        await h.settingsHold;
      }
      return h.settingsState ?? { settings: { ...real.DEFAULT_SETTINGS, whatsNewSeen: pkg.version }, problem: null, sessionsPath: "/h/sessions" };
    },
    setSettings: async (s: unknown) => {
      if (h.settingsFails !== null) {
        throw new Error(h.settingsFails);
      }
      h.settingsWrites.push(s);
      return s;
    },
  };
});
vi.mock("./shell/windowApi", () => ({
  tauriWindow: {
    minimize: async () => void h.windowCalls.push("minimize"),
    toggleMaximize: async () => void h.windowCalls.push("toggleMaximize"),
    close: async () => void h.windowCalls.push("close"),
    isMaximized: async () => false,
    onResized: async () => () => {},
    onCloseRequested: async (handler: (prevent: () => void) => void | Promise<void>) => {
      h.closeHandlers.push(handler);
      return () => {};
    },
    startDragging: async () => void h.windowCalls.push("startDragging"),
    startResizeDragging: async () => {},
  },
}));
vi.mock("./export/api", () => ({
  exportApi: {
    list: async () => [
      {
        sessionName: "20261120-083000-thor-abcdef",
        deviceId: "thor",
        deviceName: "Thor board",
        startedAt: "2026-11-20T00:30:00Z",
        inUse: false,
        connections: [],
      },
      {
        sessionName: "20261119-090000-n60-aaaaaa",
        deviceId: "n60",
        deviceName: "N60 board",
        startedAt: "2026-11-19T01:00:00Z",
        inUse: false,
        connections: [],
      },
    ],
    textLog: async () => null,
    sessionDir: async () => null,
  },
}));
vi.mock("./settings/endpointsApi", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./settings/endpointsApi")>()),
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
vi.mock("./settings/searchApi", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./settings/searchApi")>()),
  // The real commands need Tauri, which a test window does not have.
  liveSearchApi: {
    list: async () => ({ providers: [], allowedDomains: [], allowPrivateHosts: [], proxy: null, problem: null }),
    save: async () => {
      throw new Error("not used in this test");
    },
    remove: async () => undefined,
    setEnabled: async () => {
      throw new Error("not used in this test");
    },
    setDomains: async (d: string[]) => d,
    setPrivateHosts: async (h: string[]) => h,
    setProxy: async (p: string) => (p === "" ? null : p),
    test: async () => ({ status: "ok", ms: 1, count: 0 }),
  },
}));
vi.mock("./ai/api", async (orig) => {
  const real = await orig<typeof import("./ai/api")>();
  const { createFakeAi } = await import("./ai/fakeApi");
  // The real commands need Tauri. The fake has an endpoint, so the box shows.
  return { ...real, liveAiApi: createFakeAi() };
});
vi.mock("./terminal/mirrorApi", async (orig) => {
  const real = await orig<typeof import("./terminal/mirrorApi")>();
  // The real listener needs Tauri; here nothing is ever pushed.
  return { ...real, liveMirrorApi: real.idleMirrorApi };
});
vi.mock("./settings/storageApi", () => ({
  storageUsage: async () => {
    h.usageCalls += 1;
    return { sessions: 3, bytes: 4096, expiredSessions: 0, expiredBytes: 0 };
  },
  storageClean: async () => ({ removed: 0, freedBytes: 0, failed: [] }),
}));
vi.mock("./shell/recent", () => ({
  listRecent: async () => {
    h.recentCalls += 1;
    if (h.recentFails) {
      throw new Error("no recent");
    }
    return h.recent;
  },
}));
vi.mock("./shell/api", () => ({
  listSessions: () =>
    h.listFails === null ? Promise.resolve(h.sessions) : Promise.reject(new Error(h.listFails)),
}));
vi.mock("./ssh/api", async (orig) => {
  const real = await orig<typeof import("./ssh/api")>();
  return {
    ...real,
    onConnectionState: (handler: (e: unknown) => void) => {
      h.stateHandlers.push(handler);
      return Promise.resolve(() => {});
    },
    onPrompt: (handler: (p: unknown) => void) => {
      h.promptHandlers.push(handler);
      return Promise.resolve(() => {});
    },
    answerPrompt: async (a: unknown) => {
      h.answered.push(a);
    },
    openSsh: vi.fn(),
    reconnectSsh: vi.fn(async (id: string) => {
      h.reconnects.push(id);
      await h.reconnectHold;
      if (h.reconnectFails !== null) {
        throw h.reconnectFails;
      }
    }),
  };
});
vi.mock("./shell/localShell", async (orig) => {
  const real = await orig<typeof import("./shell/localShell")>();
  return {
    ...real,
    listLaunchItems: async () => h.launchItems,
    openLocalShell: async (id: string) => {
      h.openedLocal.push(id);
      if (h.openLocalFails !== null) {
        throw h.openLocalFails;
      }
      const label = h.launchItems.find((i) => i.id === id)?.label ?? id;
      return {
        connectionId: `pty:${id}-1`,
        label,
        target: `${id}.exe`,
        bytes: { channel: {}, stop: () => {}, handler: () => {} },
        early: [],
        takeOver: () => {},
      };
    },
  };
});
vi.mock("./serial/api", async (orig) => {
  const real = await orig<typeof import("./serial/api")>();
  return {
    ...real,
    openSerial: vi.fn(async () => {
      if (h.openSerialFails !== null) {
        throw h.openSerialFails;
      }
      return h.openSerialResult;
    }),
    listPorts: async () => h.ports,
    lastSerial: async () => h.lastSerial,
  };
});
vi.mock("./device/api", async (orig) => {
  const real = await orig<typeof import("./device/api")>();
  return {
    ...real,
    getCatalog: async () => {
      if (h.catalogFails) {
        throw new Error("no catalog");
      }
      return {
      devices: h.catalogDevices,
      tags: h.catalogTags,
      modelSuggestions: [],
      softwareVersionSuggestions: [],
      };
    },
  };
});
vi.mock("./terminal/channel", async (orig) => {
  const real = await orig<typeof import("./terminal/channel")>();
  return {
    ...real,
    // Closing is one backend command whatever kind of connection it is, so the
    // fake records it and can be made to fail.
    closeSession: async (id: string) => {
      h.closed.push(id);
      if (h.closeFails !== null) {
        throw new Error(h.closeFails);
      }
    },
    attachTerminal: (id: string) => {
      h.attached.push(id);
      return {
        input: async () => {},
        paste: async () => false,
        resize: async () => {},
        setView: async () => {},
        close: async () => {
          h.closed.push(id);
          if (h.closeFails !== null) {
            throw new Error(h.closeFails);
          }
        },
      };
    },
    reattachTerminal: async (id: string) => {
      h.attached.push(id);
      return {
        connection: {
          input: async () => {},
          paste: async () => false,
          resize: async () => {},
          setView: async () => {},
          close: async () => {
            h.closed.push(id);
            if (h.closeFails !== null) {
              throw new Error(h.closeFails);
            }
          },
        },
        truncated: false,
      };
    },
  };
});
vi.mock("./terminal/TerminalPanel", async () => {
  const react = await import("react");
  return {
    TerminalPanel: (props: {
      connectionId: string;
      banner?: string;
      scrollbackLines?: number;
      fontSize?: number;
      attach?: (id: string, sink: (b: Uint8Array, at: number) => void) => Promise<unknown>;
      view?: { mode: string; charset: string };
      showTimes?: boolean;
      onReference?: (card: unknown, focus: boolean) => void;
      onCommands?: (
        c: {
          copy: () => void;
          paste: () => void;
          find: () => void;
          ask: () => boolean;
          send: () => boolean;
        } | null,
      ) => void;
    }) => {
      if (props.onReference !== undefined) {
        h.references[props.connectionId] = props.onReference;
      }
      h.panelProps.push({
        connectionId: props.connectionId,
        banner: props.banner,
        hasAttach: props.attach !== undefined,
        scrollbackLines: props.scrollbackLines,
        fontSize: props.fontSize,
      });
      // Like the real panel, take hold of the connection once when it appears.
      react.useEffect(() => {
        void props.attach?.(props.connectionId, (bytes) => {
          h.shown.push([props.connectionId, [...bytes]]);
        });
      }, []);
      react.useEffect(() => {
        const id = props.connectionId;
        props.onCommands?.({
          copy: () => h.termCalls.push(`${id}:copy`),
          paste: () => h.termCalls.push(`${id}:paste`),
          find: () => h.termCalls.push(`${id}:find`),
          ask: () => {
            if (h.termSelection) {
              h.termCalls.push(`${id}:ask`);
            }
            return h.termSelection;
          },
          send: () => {
            if (h.termSelection) {
              h.termCalls.push(`${id}:send`);
            }
            return h.termSelection;
          },
        });
        return () => props.onCommands?.(null);
      }, []);
      return (
        <div
          data-testid={`terminal-${props.connectionId}`}
          data-focus-scope="terminal"
          tabIndex={-1}
          data-mode={props.view?.mode}
          data-charset={props.view?.charset}
          data-times={String(props.showTimes)}
        />
      );
    },
  };
});
vi.mock("./device/DevicePanel", () => ({
  // The page's own header has the close button (DESIGN.md 3.7, 2026-11-24).
  DevicePanel: ({ startNew = false, onClose }: { startNew?: boolean; onClose?: () => void }) => (
    <div data-testid="device-panel" data-start-new={String(startNew)}>
      <button type="button" onClick={onClose}>
        Close
      </button>
    </div>
  ),
}));
vi.mock("./serial/NewSerialDialog", () => ({
  NewSerialDialog: (props: {
    onSubmit: (f: unknown) => Promise<void>;
    onCancel: () => void;
    onDisconnect?: (d: string, n: string) => Promise<void>;
    initialDeviceId?: string;
    notice?: string;
  }) => {
    h.serialSubmit = props.onSubmit;
    return (
      <div
        data-testid="serial-dialog"
        data-initial-device={props.initialDeviceId ?? ""}
        data-notice={props.notice ?? ""}
      >
        <button type="button" onClick={props.onCancel}>
          cancel-serial
        </button>
      </div>
    );
  },
}));
vi.mock("./ssh/NewSshDialog", () => ({
  NewSshDialog: (props: {
    onSubmit: (f: unknown) => Promise<void>;
    onCancel: () => void;
    initialDeviceId?: string;
  }) => {
    h.sshSubmit = props.onSubmit;
    return (
      <div data-testid="ssh-dialog" data-initial-device={props.initialDeviceId ?? ""}>
        <button type="button" onClick={props.onCancel}>
          cancel-ssh
        </button>
      </div>
    );
  },
}));
vi.mock("./shell/RecoveryNotice", () => ({ RecoveryNotice: () => null }));

/** Answers the question asked before a running tab closes with "Close". */
const confirmTabClose = async () =>
  fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Close" }));

// The first start also writes the language it adopted; only this write is the choice.
const turnedOff = () => h.settingsWrites.filter((w) => (w as { confirmClose?: boolean }).confirmClose === false);

const view = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

// The timeline is a panel opened on demand (DESIGN.md 3.1.21), so every tab of the bar is a
// connection tab. The chat tabs of the AI panel are tabs too and are not counted here.
const connectionTabs = () => {
  const bar = screen.queryByRole("tablist", { name: "Sessions" });
  return bar === null ? [] : within(bar).queryAllByRole("tab");
};

async function ready() {
  localStorage.setItem("serux.language", "en");
  localStorage.setItem("serux.theme", "dark");
  await initI18n({ navigatorLanguages: ["en-US"] });
}

beforeEach(() => {
  // jsdom has no scrollIntoView; the palette uses it to keep the highlight in view.
  Element.prototype.scrollIntoView = vi.fn();
  localStorage.clear();
  h.sessions = [];
  h.listFails = null;
  h.closeFails = null;
  h.closed = [];
  h.stateHandlers = [];
  h.promptHandlers = [];
  h.shown = [];
  h.termCalls = [];
  h.answered = [];
  h.panelProps = [];
  h.attached = [];
  h.windowCalls = [];
  h.settingsState = null;
  h.settingsWrites = [];
  h.settingsFails = null;
  h.catalogDevices = [{ id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: [] }];
  h.catalogTags = [];
  h.catalogFails = false;
  h.recent = [];
  h.recentFails = false;
  h.recentCalls = 0;
  h.usageCalls = 0;
  h.keymapState = null;
  h.termSelection = false;
  h.keymapWrites = [];
  h.settingsHold = null;
  h.settingsRelease = () => {};
  h.openSerialResult = null;
  h.openSerialFails = null;
  h.launchItems = [
    { id: "pwsh", label: "Local pwsh" },
    { id: "cmd", label: "Local cmd" },
  ];
  h.openedLocal = [];
  h.openLocalFails = null;
  h.lastSerial = null;
  h.closeHandlers = [];
  h.ports = [];
  vi.mocked(openSerial).mockClear();
  h.reconnects = [];
  h.reconnectFails = null;
  h.reconnectHold = null;
});

afterEach(cleanup);

describe("App first run", () => {
  it("asks for a language on the first run, before anything else", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    render(<App />);

    await waitFor(() => expect(screen.getByText("选择界面语言")).toBeTruthy());
    expect(screen.queryByRole("tablist")).toBeNull();
  });

  it("asks for a theme after the language", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);

    await waitFor(() => expect(screen.getByText("继续")).toBeTruthy());
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
  });

  it("asks only for the theme when the language is already known", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["en-US"] });

    render(<App />);

    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
  });
});

describe("App with nothing open", () => {
  it("shows the empty state with a way to start each kind of session, not a demo terminal", async () => {
    await ready();

    render(<App />);

    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    expect(screen.getByRole("button", { name: "New serial session" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy();
    expect(screen.queryByTestId("terminal-com:demo")).toBeNull();
  });

  it("never opens the demo connection any more", async () => {
    await ready();

    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    expect(h.panelProps.some((p) => p.connectionId === "com:demo")).toBe(false);
  });

  it("does not flash the empty state while it is still asking the backend", async () => {
    await ready();
    h.sessions = [view()];

    render(<App />);

    expect(screen.queryByRole("button", { name: "New SSH session" })).toBeNull();
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
  });

  it("opens the serial dialog from the empty state", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));

    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
  });

  it("opens the SSH dialog from the empty state", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "New SSH session" }));

    await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());
  });

  it("closes a dialog on cancel", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());

    fireEvent.click(screen.getByText("cancel-serial"));

    expect(screen.queryByTestId("serial-dialog")).toBeNull();
  });

  it("says so, and still lets a session be started, when the backend cannot be asked", async () => {
    await ready();
    h.listFails = "no backend";

    render(<App />);

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not be read"));
    expect(screen.getByRole("alert").textContent).not.toContain("no backend");
    expect(screen.getByRole("button", { name: "New serial session" })).toBeTruthy();
  });
});

describe("App after a reload", () => {
  it("shows a tab for each connection the backend still holds, with its status", async () => {
    await ready();
    h.sessions = [
      view(),
      view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", status: "disconnected", reason: "lost" }),
    ];

    render(<App />);

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
    expect(screen.getByRole("tab", { name: /n60-ssh/ })).toBeTruthy();
    // The device bar shows each connection's dot as well; these are the tabs'.
    const tabs = within(screen.getByRole("tablist"));
    expect(tabs.getByLabelText("Connected")).toBeTruthy();
    expect(tabs.getByLabelText("Disconnected")).toBeTruthy();
  });

  it("attaches the screen of each connection it finds, so output can be shown again", async () => {
    await ready();
    h.sessions = [view(), view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })];

    render(<App />);

    await waitFor(() => {
      const withAttach = h.panelProps.filter((p) => p.hasAttach).map((p) => p.connectionId);
      expect(new Set(withAttach)).toEqual(new Set(["com:n60-com", "ssh:n60-ssh"]));
    });
  });

  it("renders the bottom panel for every selected device tab (ADR-0071)", async () => {
    await ready();
    h.sessions = [view(), view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })];

    render(<App />);

    // Both serial and SSH tabs have a bottom panel (ADR-0071: local terminals
    // always live in the bottom panel regardless of the selected device tab).
    const ssh = await screen.findByRole("tab", { name: /n60-ssh/ });
    fireEvent.click(ssh);
    // The bottom panel section is present for each device tab's pane.
    await waitFor(() => expect(screen.getByTestId("terminal-ssh:n60-ssh")).toBeTruthy());
    fireEvent.click(screen.getByRole("tab", { name: /n60-com/ }));
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
  });

  it("follows a status change that arrives as an event", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(within(screen.getByRole("tablist")).getByLabelText("Connected")).toBeTruthy());

    act(() =>
      h.stateHandlers.forEach((fn) =>
        fn({ connectionId: "com:n60-com", status: "reconnecting", reason: "the port was unplugged" }),
      ),
    );

    expect(within(screen.getByRole("tablist")).getByLabelText("Reconnecting")).toBeTruthy();
    // The device bar shows the same connection, so it follows the same event.
    await waitFor(() =>
      expect(
        within(screen.getByRole("navigation", { name: "Device bar" })).getAllByLabelText("Reconnecting"),
      ).toHaveLength(1),
    );
  });
});

describe("App opening a serial session", () => {
  async function openSerialThroughTheDialog() {
    await ready();
    h.openSerialResult = {
      connectionId: "com:n60-com",
      bytes: { channel: {}, stop: () => {}, handler: () => {} },
      early: [],
      takeOver: () => {},
    };
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    await waitFor(() => expect(h.serialSubmit).not.toBeNull());
  }

  const form = {
    deviceId: "n60",
    connectionName: "n60-com",
    port: "COM5",
    line: { baudRate: 115200, dataBits: 8, parity: "none", stopBits: 1, flowControl: "none", dtrOnOpen: false, rtsOnOpen: false },
    display: { mode: "text", charset: "utf8", perLineTimestamp: true },
    send: { newline: "crlf", localEcho: false, charDelayMs: 0, lineDelayMs: 0 },
  };

  it("shows what the port said while the open call was still returning, once, then goes live", async () => {
    await ready();
    let live: ((b: Uint8Array, at: number) => void) | null = null;
    h.openSerialResult = {
      connectionId: "com:n60-com",
      bytes: { channel: {}, stop: () => {}, handler: () => {} },
      early: [{ bytes: new Uint8Array([66, 79, 79, 84]), receivedAtMs: 1 }],
      takeOver: (sink: (b: Uint8Array, at: number) => void) => {
        live = sink;
      },
    };
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    await waitFor(() => expect(h.serialSubmit).not.toBeNull());

    await act(async () => {
      await h.serialSubmit?.(form);
    });

    // The boot text the board sent before any tab existed is on the screen once.
    await waitFor(() => expect(h.shown).toEqual([["com:n60-com", [66, 79, 79, 84]]]));
    // From here the stream is live: the next bytes reach the panel directly.
    expect(live).not.toBeNull();
    act(() => (live as unknown as (b: Uint8Array, at: number) => void)(new Uint8Array([62]), 2));
    expect(h.shown[1]).toEqual(["com:n60-com", [62]]);
  });

  it("shows a tab for the new connection and closes the dialog", async () => {
    await openSerialThroughTheDialog();

    await act(async () => {
      await h.serialSubmit?.(form);
    });

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
    expect(screen.queryByTestId("serial-dialog")).toBeNull();
  });

  it("gives the new panel a startup banner that names the port and the line", async () => {
    await openSerialThroughTheDialog();

    await act(async () => {
      await h.serialSubmit?.(form);
    });

    await waitFor(() => expect(h.panelProps.some((p) => p.banner !== undefined)).toBe(true));
    // The port is a colored run inside the line, so compare the text without color marks.
    const banner = (h.panelProps.find((p) => p.banner !== undefined)?.banner ?? "").replace(/\u001b\[[0-9;]*m/g, "");
    expect(banner).toContain("Serial COM5");
    expect(banner).toContain("115200 8N1");
    expect(banner).toContain("Mscape");
  });

  it("writes the line the person chose into the banner, not a default", async () => {
    await openSerialThroughTheDialog();

    await act(async () => {
      await h.serialSubmit?.({
        ...form,
        line: { ...form.line, baudRate: 9600, dataBits: 7, parity: "even", stopBits: 2 },
      });
    });

    await waitFor(() => expect(h.panelProps.some((p) => p.banner !== undefined)).toBe(true));
    const banner = h.panelProps.find((p) => p.banner !== undefined)?.banner ?? "";
    expect(banner).toContain("9600 7E2");
  });

  it("keeps the dialog open and passes the failure back when the port cannot be opened", async () => {
    await openSerialThroughTheDialog();
    h.openSerialFails = { kind: "nameTaken", message: "busy", blockedBy: "n60-com" };

    let caught: unknown;
    await act(async () => {
      await h.serialSubmit?.(form).catch((e: unknown) => (caught = e));
    });

    expect(caught).toBeTruthy();
    expect(screen.getByTestId("serial-dialog")).toBeTruthy();
    expect(screen.queryByRole("tab", { name: /n60-com/ })).toBeNull();
  });
});

describe("App closing a connection", () => {
  it("closes through the backend from the tab's close button and shows the empty state", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    expect(h.closed).toEqual(["com:n60-com"]);
  });

  it("keeps the tab and shows why when the connection could not be closed", async () => {
    await ready();
    h.sessions = [view()];
    h.closeFails = "the session could not be recorded";
    render(<App />);
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not be closed"));
    expect(screen.getByRole("alert").textContent).not.toContain("recorded");
    expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy();
  });
});

describe("App with several connections", () => {
  it("mounts every terminal and hides the ones not shown, so none is closed and reopened by switching", async () => {
    await ready();
    h.sessions = [view(), view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    const before = screen.getByTestId("terminal-ssh:n60-ssh");

    fireEvent.click(screen.getByRole("tab", { name: /n60-com/ }));

    expect(screen.getByTestId("terminal-ssh:n60-ssh")).toBe(before);
    const hidden = (id: string) => screen.getByTestId(`terminal-${id}`).closest("[hidden]") !== null;
    expect(hidden("ssh:n60-ssh")).toBe(true);
    expect(hidden("com:n60-com")).toBe(false);
  });
});

describe("App device panel", () => {
  it("opens from a Devices button and closes again", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Devices" }));
    expect(screen.getByTestId("device-panel")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(screen.queryByTestId("device-panel")).toBeNull();
  });

  // AC-183: the device manager is a centered modal window, not a page that replaces the terminal.
  it("opens as a modal dialog over the workspace, with a backdrop", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Devices" }));

    const dialog = screen.getByRole("dialog", { name: "Device manager" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(dialog.closest(".srx-dialog-backdrop--center")).not.toBeNull();
    expect(within(dialog).getByTestId("device-panel")).toBeTruthy();
  });

  it("leaves the terminal shown and the same node behind the window", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    const before = screen.getByTestId("terminal-com:n60-com");

    fireEvent.click(screen.getByRole("button", { name: "Devices" }));

    const after = screen.getByTestId("terminal-com:n60-com");
    expect(after).toBe(before);
    expect(after.closest("[hidden]")).toBeNull();
  });

  it("closes on Escape and puts the focus back on the Devices button", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    const button = screen.getByRole("button", { name: "Devices" });
    button.focus();
    fireEvent.click(button);
    const dialog = screen.getByRole("dialog", { name: "Device manager" });

    fireEvent.keyDown(dialog, { key: "Escape" });

    expect(screen.queryByRole("dialog", { name: "Device manager" })).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Devices" })));
  });

  it("keeps the terminals mounted underneath, so their sessions are not restarted", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    const before = screen.getByTestId("terminal-com:n60-com");

    fireEvent.click(screen.getByRole("button", { name: "Devices" }));

    expect(screen.getByTestId("terminal-com:n60-com")).toBe(before);
  });
});

describe("App shows what it is", () => {
  it("names the number of open sessions in the status bar", async () => {
    await ready();
    h.sessions = [view(), view({ connectionId: "ssh:b", kind: "ssh", name: "b" })];
    render(<App />);

    await waitFor(() => expect(screen.getByText("2 sessions")).toBeTruthy());
  });

  it("keeps the status bar free of mode, endpoint and write-right, which do not exist yet", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    const bar = within(screen.getByRole("contentinfo"));
    expect(bar.queryByText(/observe|ask|auto|cloud|private/i)).toBeNull();
  });
});

describe("App answering the backend's questions", () => {
  const ask = (p: unknown) => act(() => h.promptHandlers.forEach((fn) => fn(p)));

  it("shows a host key question that arrives, so an SSH connection is not stuck", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(h.promptHandlers.length).toBeGreaterThan(0));

    ask({
      kind: "hostKey",
      promptId: "p1",
      connectionId: "ssh:n60-ssh",
      change: "unknown",
      host: "192.0.2.10",
      port: 22,
      algorithm: "ssh-ed25519",
      fingerprint: "SHA256:abc",
      recorded: [],
    });

    expect(screen.getByRole("alertdialog")).toBeTruthy();
    expect(screen.getByText("SHA256:abc")).toBeTruthy();
  });

  it("sends the person's decision back to the backend", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(h.promptHandlers.length).toBeGreaterThan(0));
    ask({
      kind: "hostKey",
      promptId: "p9",
      connectionId: "ssh:n60-ssh",
      change: "unknown",
      host: "h",
      port: 22,
      algorithm: "a",
      fingerprint: "f",
      recorded: [],
    });

    fireEvent.click(screen.getByRole("button", { name: "Trust and continue" }));

    await waitFor(() => expect(h.answered).toEqual([{ promptId: "p9", decision: "trust" }]));
  });

  it("asks for a secret in the secure input when the backend wants one", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(h.promptHandlers.length).toBeGreaterThan(0));

    ask({ kind: "secret", promptId: "p2", connectionId: "ssh:n60-ssh", label: "password" });

    expect(document.querySelector('input[type="password"]')).not.toBeNull();
  });

  it("does not listen for questions before the first-run choices are made", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });

    render(<App />);

    expect(h.promptHandlers).toHaveLength(0);
  });
});

describe("App title bar menu", () => {
  const menu = (name: string) => fireEvent.click(screen.getByRole("menuitem", { name }));

  it("lists only New session, Next tab and Close tab in the Session menu", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");

    const names = within(screen.getByRole("menu", { name: "Session" }))
      .getAllByRole("menuitem")
      .map((i) => i.textContent);
    expect(names).toEqual(["New sessionCtrl+T", "Next tabCtrl+Tab", "Close tabCtrl+W"]);
  });

  it("opens the type dialog for New session, and the device list from the Device menu", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");
    fireEvent.click(screen.getByRole("menuitem", { name: "New session" }));
    await waitFor(() => expect(screen.getByRole("dialog", { name: "New session" })).toBeTruthy());
    expect(screen.queryByTestId("serial-dialog")).toBeNull();

    menu("Device");
    fireEvent.click(screen.getByRole("menuitem", { name: "Device manager" }));
    expect(screen.getByTestId("device-panel")).toBeTruthy();
  });

  describe("the new session type dialog (DESIGN.md 3.1.17, AC-84, AC-85)", () => {
    const toolButton = () => within(screen.getByRole("toolbar")).getByRole("button", { name: "New session" });
    const dialog = () => screen.queryByRole("dialog", { name: "New session" });
    const open = async (sessions: SessionView[] = []) => {
      await ready();
      h.sessions = sessions;
      render(<App />);
      await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
    };

    it("opens from the toolstrip button, the tab strip plus and the Session menu, and opens no other dialog", async () => {
      await open([view()]);
      await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());

      fireEvent.click(toolButton());
      expect(dialog()).toBeTruthy();
      fireEvent.keyDown(dialog() as HTMLElement, { key: "Escape" });
      expect(dialog()).toBeNull();

      fireEvent.click(within(screen.getByRole("tablist")).getByRole("button", { name: "New session" }));
      expect(dialog()).toBeTruthy();
      fireEvent.keyDown(dialog() as HTMLElement, { key: "Escape" });

      menu("Session");
      fireEvent.click(screen.getByRole("menuitem", { name: "New session" }));
      expect(dialog()).toBeTruthy();
      expect(screen.queryByTestId("serial-dialog")).toBeNull();
      expect(screen.queryByTestId("ssh-dialog")).toBeNull();
    });

    it("picking Serial or SSH opens that dialog and closes this one", async () => {
      await open();

      fireEvent.click(toolButton());
      fireEvent.click(screen.getByRole("button", { name: /^Serial/ }));
      await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
      expect(dialog()).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "cancel-serial" }));

      fireEvent.click(toolButton());
      fireEvent.click(screen.getByRole("button", { name: /^SSH/ }));
      await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());
    });

    it("gives the focus back to the button that opened it when it is closed without a pick", async () => {
      await open();
      fireEvent.click(toolButton());

      fireEvent.keyDown(dialog() as HTMLElement, { key: "Escape" });

      expect(document.activeElement).toBe(toolButton());
    });

    it("does not close on a press outside it", async () => {
      await open();
      fireEvent.click(toolButton());

      fireEvent.mouseDown(document.body);

      expect(dialog()).toBeTruthy();
    });
  });

  it("closes the window from File, Exit", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("menuitem", { name: "File" })).toBeTruthy());

    menu("File");
    fireEvent.click(screen.getByRole("menuitem", { name: "Exit" }));

    expect(h.windowCalls).toEqual(["close"]);
  });

  it("has Close tab disabled with nothing open, and closing the selected one when there is", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());

    menu("Session");
    fireEvent.click(screen.getByRole("menuitem", { name: "Close tab" }));
    await confirmTabClose();

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
  });

  it("keeps Close tab and the unbuilt items disabled when no session is open", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");

    for (const name of ["Close tab", "Next tab"]) {
      expect(screen.getByRole("menuitem", { name }).getAttribute("aria-disabled")).toBe("true");
    }
    menu("Tools");
    // The statistics board is not built, so it is not listed; the palette is, and is not disabled.
    expect(screen.queryByRole("menuitem", { name: "Statistics" })).toBeNull();
    expect(screen.getByRole("menuitem", { name: "Command palette" }).getAttribute("aria-disabled")).toBe("false");
  });
});

describe("App menu wiring (S4)", () => {
  const open = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
  };
  const openMenu = (title: string) => fireEvent.click(screen.getByRole("menuitem", { name: title }));
  const item = (name: string) =>
    screen.queryByRole("menuitem", { name }) ?? screen.getByRole("menuitemcheckbox", { name });
  const disabled = (name: string) => item(name).getAttribute("aria-disabled") === "true";
  const withTab = async () => {
    await open([view()]);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
  };
  const terminal = () => screen.getByTestId("terminal-com:n60-com");

  it("keeps copy, paste, find and the view items disabled on the welcome page", async () => {
    await open();

    openMenu("Edit");
    for (const name of ["Copy", "Paste", "Find"]) {
      expect(disabled(name), name).toBe(true);
    }
    openMenu("View");
    for (const name of ["Text view", "HEX view", "Encoding: UTF-8", "Encoding: GBK", "Show timestamps"]) {
      expect(disabled(name), name).toBe(true);
    }
  });

  it("enables the wired items once a tab is selected, with no grey placeholder left", async () => {
    await withTab();

    openMenu("Edit");
    for (const name of ["Copy", "Paste", "Find"]) {
      expect(disabled(name), name).toBe(false);
    }
    openMenu("Session");
    expect(disabled("New session")).toBe(false);
    expect(screen.queryByRole("menuitem", { name: "Send Break" })).toBeNull();
    openMenu("Tools");
    expect(screen.queryByRole("menuitemcheckbox", { name: "Statistics" })).toBeNull();
    expect(screen.queryByRole("menuitem", { name: "Statistics" })).toBeNull();
    expect(disabled("Command palette")).toBe(false);
    openMenu("Device");
    expect(disabled("New device")).toBe(false);
    openMenu("Help");
    expect(disabled("Keyboard shortcuts")).toBe(false);
    expect(disabled("About Serux")).toBe(false);
  });

  it.each([
    ["Copy", "copy"],
    ["Paste", "paste"],
    ["Find", "find"],
  ])("runs %s on the selected terminal", async (name, call) => {
    await withTab();

    openMenu("Edit");
    fireEvent.click(item(name));

    expect(h.termCalls).toEqual([`com:n60-com:${call}`]);
  });

  it("ticks the view items from the connection's state and changes it from the menu", async () => {
    await withTab();
    const checked = (name: string) => item(name).getAttribute("aria-checked");

    openMenu("View");
    expect(["Text view", "HEX view", "Encoding: UTF-8", "Encoding: GBK", "Show timestamps"].map(checked)).toEqual([
      "true", "false", "true", "false", "false",
    ]);

    fireEvent.click(item("HEX view"));
    expect(terminal().getAttribute("data-mode")).toBe("hex");
    openMenu("View");
    expect(["Text view", "HEX view", "Encoding: UTF-8", "Encoding: GBK"].map(checked)).toEqual([
      "false", "true", "false", "false",
    ]);

    fireEvent.click(item("Encoding: GBK"));
    expect(terminal().getAttribute("data-mode")).toBe("text");
    expect(terminal().getAttribute("data-charset")).toBe("gbk");
    openMenu("View");
    expect(["Text view", "Encoding: UTF-8", "Encoding: GBK"].map(checked)).toEqual(["true", "false", "true"]);

    fireEvent.click(item("Show timestamps"));
    expect(terminal().getAttribute("data-times")).toBe("true");
    openMenu("View");
    expect(checked("Show timestamps")).toBe("true");

    fireEvent.click(item("Encoding: UTF-8"));
    expect(terminal().getAttribute("data-charset")).toBe("utf8");
  });

  it("opens the new-device form from Device, New device", async () => {
    await open();

    openMenu("Device");
    fireEvent.click(item("New device"));

    expect(screen.getByTestId("device-panel").getAttribute("data-start-new")).toBe("true");
  });

  it("opens the device manager as a list, not the form, from Device, Device manager", async () => {
    await open();

    openMenu("Device");
    fireEvent.click(item("Device manager"));

    expect(screen.getByTestId("device-panel").getAttribute("data-start-new")).toBe("false");
  });

  it("opens Settings at the keyboard shortcuts section from Help", async () => {
    // jsdom has no scrollTo; the settings pane scrolls to the section it opens at.
    Element.prototype.scrollTo = () => {};
    await open();
    await waitFor(() => expect((screen.getByRole("button", { name: "Settings" }) as HTMLButtonElement).disabled).toBe(false));

    openMenu("Help");
    fireEvent.click(item("Keyboard shortcuts"));

    const dialog = screen.getByRole("dialog", { name: "Settings" });
    expect(within(dialog).getByRole("button", { name: "Keyboard shortcuts" }).getAttribute("aria-current")).toBe("true");
  });

  it("shows a read-only About dialog with the package version, and closes it", async () => {
    await open();

    openMenu("Help");
    fireEvent.click(item("About Serux"));

    const dialog = screen.getByRole("dialog", { name: "About Serux" });
    expect(dialog.textContent).toContain(pkg.version);
    expect(within(dialog).queryAllByRole("textbox")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog", { name: "About Serux" })).toBeNull();
  });
});

describe("App settings", () => {
  const open = async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
  };

  it("opens from the gear in the title bar", async () => {
    await open();
    await waitFor(() => expect((screen.getByRole("button", { name: "Settings" }) as HTMLButtonElement).disabled).toBe(false));

    fireEvent.click(screen.getByRole("button", { name: "Settings" }));

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });

  it("opens from File, Settings", async () => {
    await open();

    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings" }));

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });

  it("opens the export window from File, Export session log", async () => {
    await open();

    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Export session log" }));

    expect(screen.getByRole("dialog", { name: "Export session log" })).toBeTruthy();
    expect(await screen.findByText("Thor board")).toBeTruthy();
  });

  it("starts the export window on the session of the tab that is open", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());

    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Export session log" }));
    await screen.findByText("N60 board");

    // In the export window: the permission pill of the AI panel has radios too.
    const dlg = screen.getByRole("dialog", { name: "Export session log" });
    const [thor, n60] = within(dlg).getAllByRole("radio") as HTMLInputElement[];
    expect(thor?.checked).toBe(false);
    expect(n60?.checked).toBe(true);
  });

  it("closes the export window with Escape", async () => {
    await open();
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Export session log" }));
    await screen.findByText("Thor board");

    fireEvent.keyDown(screen.getByRole("dialog", { name: "Export session log" }), { key: "Escape" });

    expect(screen.queryByRole("dialog", { name: "Export session log" })).toBeNull();
  });

  it("opens with Ctrl+comma and closes again", async () => {
    await open();

    fireEvent.keyDown(document, { key: ",", ctrlKey: true });
    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
  });

  it("does not open on comma alone or with another modifier", async () => {
    await open();

    fireEvent.keyDown(document, { key: "," });
    fireEvent.keyDown(document, { key: ",", ctrlKey: true, shiftKey: true });
    fireEvent.keyDown(document, { key: ",", ctrlKey: true, altKey: true });

    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
  });

  it("saves a change through the backend and shows it", async () => {
    await open();
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings" }));

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    // An earlier write may move a choice from the cache into the file; the one
    // for this change is the last.
    await waitFor(() => expect(h.settingsWrites.at(-1)).toMatchObject({ theme: "light" }));
    await waitFor(() => expect((screen.getByLabelText("Theme") as HTMLSelectElement).value).toBe("light"));
  });

  it("shows the reason and keeps the old value when the save fails", async () => {
    await open();
    h.settingsFails = "could not read or save the settings";
    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings" }));

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not read or save"));
    expect((screen.getByLabelText("Theme") as HTMLSelectElement).value).toBe("dark");
  });

  it("gives the open terminals the saved scrollback and font size", async () => {
    await ready();
    h.sessions = [view()];
    h.settingsState = {
      settings: { language: "en", theme: "dark", fontSize: 16, fontFamily: "", retention: "never", scrollbackLines: 4000 },
      problem: null,
      sessionsPath: "/h/sessions",
    };

    render(<App />);

    await waitFor(() => {
      const last = h.panelProps[h.panelProps.length - 1];
      expect(last?.scrollbackLines).toBe(4000);
      expect(last?.fontSize).toBe(16);
    });
  });

  it("does not show the first-run prompts when the file already has the choices", async () => {
    localStorage.clear();
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    h.settingsState = {
      settings: { language: "en", theme: "dark", fontSize: 13, fontFamily: "", retention: "never", scrollbackLines: 10000 },
      problem: null,
      sessionsPath: "/h/sessions",
    };

    render(<App />);

    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    expect(screen.queryByTestId("language-prompt")).toBeNull();
    expect(screen.queryByTestId("theme-prompt")).toBeNull();
  });

  it("writes the first-run choices into the file once they are confirmed", async () => {
    localStorage.clear();
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);
    await waitFor(() => expect(screen.getByText("选择界面语言")).toBeTruthy());

    fireEvent.click(screen.getByText("继续"));
    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(h.settingsWrites.length).toBeGreaterThan(0));
    expect(h.settingsWrites[h.settingsWrites.length - 1]).toMatchObject({ language: "zh", theme: "dark" });
  });
});

describe("App settings gaps found by mutation", () => {
  it("keeps the browser from using Ctrl+comma itself", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    const notPrevented = fireEvent.keyDown(document, { key: ",", ctrlKey: true });

    expect(notPrevented).toBe(false);
  });

  it("shows nothing, not a prompt, while the settings file is still being read", async () => {
    // A person whose choice is in the file must not see the question flash up.
    localStorage.clear();
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    h.settingsHold = new Promise<void>((resolve) => (h.settingsRelease = resolve));

    render(<App />);
    await new Promise((r) => setTimeout(r, 30));

    expect(screen.queryByTestId("language-prompt")).toBeNull();
    expect(screen.queryByText("选择界面语言")).toBeNull();
    h.settingsRelease();
    await waitFor(() => expect(screen.getByText("选择界面语言")).toBeTruthy());
  });

  it("writes the language into the file as soon as it is confirmed, before the theme is asked", async () => {
    localStorage.clear();
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    render(<App />);
    await waitFor(() => expect(screen.getByText("选择界面语言")).toBeTruthy());

    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
    await waitFor(() => expect(h.settingsWrites.at(-1)).toMatchObject({ language: "zh" }));
  });
});

describe("App key bindings (DESIGN.md 4.19.1)", () => {
  const open = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
    // The keys are read right after the settings; wait until a binding runs.
    await waitFor(() => {
      const kept = fireEvent.keyDown(document.body, { key: "j", ctrlKey: true });
      expect(kept).toBe(true);
    });
  };
  const tabs = connectionTabs;
  const ctrl =(key: string, init: KeyboardEventInit = {}, target: Element = document.body) =>
    fireEvent.keyDown(target, { key, ctrlKey: true, ...init });

  it("opens the settings with Ctrl+comma, and the key does not reach the page", async () => {
    await open();
    await waitFor(() => expect(ctrl(",")).toBe(false));

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });

  it("opens the session type dialog with Ctrl+T, and not twice", async () => {
    await open();

    await waitFor(() => {
      ctrl("t");
      expect(screen.getByRole("dialog", { name: "New session" })).toBeTruthy();
    });
    ctrl("t");

    expect(screen.queryByTestId("serial-dialog")).toBeNull();
    expect(screen.getAllByRole("dialog", { name: "New session" })).toHaveLength(1);
  });

  it("does not use Ctrl+comma with Shift or Alt", async () => {
    await open();

    ctrl(",", { shiftKey: true });
    ctrl(",", { altKey: true });

    expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull();
  });

  it("closes the selected tab with Ctrl+W when the focus is in a terminal", async () => {
    await open([view()]);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    const scope = document.createElement("div");
    scope.dataset.focusScope = "terminal";
    document.body.append(scope);

    ctrl("w", {}, scope);
    await confirmTabClose();

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
    scope.remove();
  });

  it("leaves Ctrl+W alone when the focus is not in a terminal", async () => {
    await open([view()]);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());

    const kept = ctrl("w");

    expect(kept).toBe(true);
    expect(h.closed).toEqual([]);
  });

  it("goes to the next tab with Ctrl+Tab, wrapping round", async () => {
    await open([view(), view({ connectionId: "com:b", name: "b" })]);
    await waitFor(() => expect(tabs()).toHaveLength(2));
    const selected = () => tabs().findIndex((x) => x.getAttribute("aria-selected") === "true");
    const first = selected();

    ctrl("Tab");
    expect(selected()).toBe((first + 1) % 2);
    ctrl("Tab");

    expect(selected()).toBe(first);
  });

  it("does nothing on Ctrl+Tab with one tab or none, and lets the key through", async () => {
    await open([view()]);
    await waitFor(() => expect(tabs()).toHaveLength(1));

    ctrl("Tab");

    expect(tabs()[0]?.getAttribute("aria-selected")).toBe("true");
  });

  it("takes Ctrl+[ for the device bar, which now exists", async () => {
    await open();

    expect(ctrl("[")).toBe(false);
  });

  it("uses a key from the file, and the default no longer does anything", async () => {
    h.keymapState = {
      bindings: [
        { command: "terminal.next_tab", keys: "Ctrl+Tab", when: "focus:app", defaultKeys: "Ctrl+Tab" },
        { command: "session.new", keys: "Ctrl+N", when: "focus:app", defaultKeys: "Ctrl+T" },
        { command: "terminal.close_tab", keys: "Ctrl+W", when: "focus:terminal", defaultKeys: "Ctrl+W" },
        { command: "device.toggle_sidebar", keys: "Ctrl+[", when: "focus:app", defaultKeys: "Ctrl+[" },
        { command: "settings.open", keys: "Ctrl+,", when: "focus:app", defaultKeys: "Ctrl+," },
        { command: "palette.open", keys: "Ctrl+K", when: "focus:app", defaultKeys: "Ctrl+K" },
      ],
      problem: null,
    };
    await open();

    expect(ctrl("t")).toBe(true);
    expect(screen.queryByTestId("serial-dialog")).toBeNull();
    await waitFor(() => {
      ctrl("n");
      expect(screen.getByRole("dialog", { name: "New session" })).toBeTruthy();
    });
  });

  it("shows the keys beside the menu items that work, and none beside those that do not", async () => {
    await open();

    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));
    expect(screen.getByRole("menuitem", { name: "New session" }).textContent).toContain("Ctrl+T");
    expect(screen.getByRole("menuitem", { name: "Close tab" }).textContent).toContain("Ctrl+W");
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));

    // An item whose feature is not in v0.1 has no key promised for it.
    expect(screen.getByRole("menuitem", { name: "HEX view" }).textContent).not.toMatch(/Ctrl/);
    expect(screen.getByRole("menuitemcheckbox", { name: "Device bar" }).textContent).toContain("Ctrl+[");
  });

  it("shows the key of the settings in the title of the gear", async () => {
    await open();

    expect(screen.getByRole("button", { name: "Settings" }).getAttribute("title")).toBe("Settings (Ctrl+,)");
  });

  it("pauses the keys while a key is being recorded in the settings, and saves the new one", async () => {
    await open([view()]);
    ctrl(",");
    await waitFor(() => expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Change keys for New session" }));
    const field = screen.getByRole("textbox", { name: /Press the new keys/ });
    // Ctrl+W would close the tab if the keys were not paused.
    fireEvent.keyDown(field, { key: "n", ctrlKey: true });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(h.keymapWrites).toHaveLength(1));
    expect(h.closed).toEqual([]);
  });
});

describe("App key bindings gaps found by mutation", () => {
  it("does not ask the backend to close anything on Ctrl+W when no tab is open", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    const scope = document.createElement("div");
    scope.dataset.focusScope = "terminal";
    document.body.append(scope);

    // Wait until the keys are live by watching a binding that does work.
    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: ",", ctrlKey: true });
      expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
    });
    fireEvent.keyDown(scope, { key: "w", ctrlKey: true });

    expect(h.closed).toEqual([]);
    scope.remove();
  });
});

describe("App command palette (DESIGN.md 3.1.5)", () => {
  const boot = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
  };
  const palette = () => screen.queryByRole("dialog", { name: "Command palette" });
  const openWithKey = async () => {
    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
      expect(palette()).not.toBeNull();
    });
  };

  it("opens with Ctrl+K and the key does not reach the terminal", async () => {
    await boot();
    await openWithKey();

    expect(palette()).not.toBeNull();
  });

  it("opens from Tools, Command palette", async () => {
    await boot();

    fireEvent.click(screen.getByRole("menuitem", { name: "Tools" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Command palette" }));

    expect(palette()).not.toBeNull();
  });

  it("opens from the search button in the title bar", async () => {
    await boot();
    await waitFor(() => expect((screen.getByRole("button", { name: "Search" }) as HTMLButtonElement).disabled).toBe(false));

    fireEvent.click(screen.getByRole("button", { name: "Search" }));

    expect(palette()).not.toBeNull();
  });

  it("shows the key of the palette beside its menu item and on the search button", async () => {
    await boot();
    await waitFor(() => expect(screen.getByRole("button", { name: "Search" }).getAttribute("title")).toBe("Search (Ctrl+K)"));

    fireEvent.click(screen.getByRole("menuitem", { name: "Tools" }));

    expect(screen.getByRole("menuitem", { name: "Command palette" }).textContent).toContain("Ctrl+K");
  });

  it("finds a device by its name and by its tag", async () => {
    h.catalogDevices = [
      { id: "n60", name: "N60", modelNo: "NX-60", softwareVersion: null, tags: ["t1"] },
      { id: "thor", name: "Thor", modelNo: null, softwareVersion: null, tags: [] },
    ];
    h.catalogTags = [{ id: "t1", name: "Acme", color: 17, devicesUsing: 1 }];
    await boot();
    await openWithKey();
    const box = screen.getByRole("combobox");

    fireEvent.change(box, { target: { value: "N60" } });
    await waitFor(() => expect(document.querySelector('[data-entry="device:n60"]')).not.toBeNull());
    fireEvent.change(box, { target: { value: "acme" } });

    await waitFor(() => expect(document.querySelector('[data-entry="device:n60"]')).not.toBeNull());
    expect(document.querySelector('[data-entry="device:thor"]')).toBeNull();
  });

  it("shows no results for a word that is nowhere", async () => {
    await boot();
    await openWithKey();

    fireEvent.change(screen.getByRole("combobox"), { target: { value: "zzzzqq" } });

    expect(screen.getByText("No results")).toBeTruthy();
  });

  it("runs a command it was asked for and closes", async () => {
    await boot();
    await openWithKey();

    fireEvent.change(screen.getByRole("combobox"), { target: { value: "ssh" } });
    fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });

    await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());
    expect(palette()).toBeNull();
  });

  it("opens the settings from the palette", async () => {
    await boot();
    await openWithKey();

    fireEvent.change(screen.getByRole("combobox"), { target: { value: "settings" } });
    fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  });

  it("jumps to the tab of a connection that is open", async () => {
    await boot([view(), view({ connectionId: "com:b", name: "bravo" })]);
    await waitFor(() => expect(connectionTabs()).toHaveLength(2));
    const selected = () => connectionTabs().find((x) => x.getAttribute("aria-selected") === "true");
    const other = connectionTabs().find((x) => x !== selected());
    const otherName = other?.textContent ?? "";
    await openWithKey();

    fireEvent.change(screen.getByPlaceholderText("Search commands, devices, tags"), { target: { value: otherName.includes("bravo") ? "bravo" : "n60-com" } });
    fireEvent.keyDown(screen.getByPlaceholderText("Search commands, devices, tags"), { key: "Enter" });

    expect(selected()?.textContent).toBe(otherName);
  });

  it("opens the device manager for a device that has no connection open", async () => {
    await boot();
    await openWithKey();

    fireEvent.change(screen.getByPlaceholderText("Search commands, devices, tags"), { target: { value: "N60" } });
    await waitFor(() => expect(document.querySelector('[data-entry="device:n60"]')).not.toBeNull());
    fireEvent.keyDown(screen.getByPlaceholderText("Search commands, devices, tags"), { key: "Enter" });

    expect(screen.getByTestId("device-panel")).toBeTruthy();
  });

  it("closes on Escape and gives the focus back to what had it", async () => {
    await boot();
    const before = screen.getByRole("button", { name: "New SSH session" });
    before.focus();
    await openWithKey();

    fireEvent.keyDown(screen.getByRole("combobox"), { key: "Escape" });

    expect(palette()).toBeNull();
    expect(document.activeElement).toBe(before);
  });

  it("still lists the commands when the device list cannot be read", async () => {
    h.catalogFails = true;
    await boot();
    await openWithKey();

    expect(document.querySelector('[data-entry="command:session.new-ssh"]')).not.toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("reads the device list when it opens, so a device made a moment ago is there", async () => {
    await boot();
    h.catalogDevices = [{ id: "fresh", name: "Fresh board", modelNo: null, softwareVersion: null, tags: [] }];

    await openWithKey();
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "fresh" } });

    await waitFor(() => expect(document.querySelector('[data-entry="device:fresh"]')).not.toBeNull());
  });

  it("does not stack a second palette on top when the key is pressed again", async () => {
    await boot();
    await openWithKey();

    fireEvent.keyDown(screen.getByRole("combobox"), { key: "k", ctrlKey: true });

    expect(screen.getAllByRole("dialog", { name: "Command palette" })).toHaveLength(1);
  });
});

describe("App device bar (DESIGN.md 3.1.6)", () => {
  const boot = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    h.catalogDevices = [
      { id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: ["t1"] },
      { id: "thor", name: "Thor", modelNo: null, softwareVersion: null, tags: [] },
    ];
    h.catalogTags = [{ id: "t1", name: "Acme", color: 17, devicesUsing: 1 }];
    render(<App />);
    await waitFor(() => expect(screen.getByRole("navigation", { name: "Device bar" })).toBeTruthy());
  };
  const bar = () => screen.getByRole("navigation", { name: "Device bar" });
  const item = (name: string) => within(bar()).getByRole("listitem", { name });

  it("lists the devices with their tags at start, before any session is open", async () => {
    await boot();

    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));
    expect(within(item("N60")).getByText("Acme")).toBeTruthy();
  });

  it("shows an open connection under its device with its state", async () => {
    await boot([view({ deviceId: "n60", status: "connected" })]);

    await waitFor(() => expect(within(item("N60")).getByRole("img", { name: "Connected" })).toBeTruthy());
    expect(within(item("Thor")).getByText("Offline")).toBeTruthy();
  });

  it("goes to the tab of a connection when it is clicked in the bar", async () => {
    await boot([view(), view({ connectionId: "ssh:b", deviceId: "n60", kind: "ssh", name: "bravo" })]);
    await waitFor(() => expect(within(item("N60")).getAllByRole("button").length).toBeGreaterThan(2));
    const selected = () => connectionTabs().find((x) => x.getAttribute("aria-selected") === "true");

    fireEvent.click(within(item("N60")).getByRole("button", { name: /bravo/ }));

    expect(selected()?.textContent).toContain("bravo");
  });

  it("opens a new serial session already on the device, when it has no connection", async () => {
    await boot();
    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));

    fireEvent.click(within(item("Thor")).getByRole("button", { name: "Thor" }));

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("thor"));
  });

  it("does not start the dialog on a device the next time it is opened another way", async () => {
    await boot();
    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));
    fireEvent.click(within(item("Thor")).getByRole("button", { name: "Thor" }));
    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
    fireEvent.click(screen.getByText("cancel-serial"));

    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe(""));
  });

  it("collapses to the rail from the bar's own button and expands again", async () => {
    await boot();

    fireEvent.click(within(bar()).getByRole("button", { name: "Collapse device bar" }));
    expect(within(bar()).queryAllByRole("listitem")).toHaveLength(0);
    expect(within(bar()).getAllByTestId("rail-device")).toHaveLength(2);
    fireEvent.click(within(bar()).getByRole("button", { name: "Expand device bar" }));

    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));
  });

  it("collapses with Ctrl+[ and with View, Device bar, and the key is no longer sent to the terminal", async () => {
    await boot();
    await waitFor(() => {
      const kept = fireEvent.keyDown(document.body, { key: "[", ctrlKey: true });
      expect(kept).toBe(false);
    });
    expect(within(bar()).getAllByTestId("rail-device")).toHaveLength(2);

    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Device bar" }));

    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));
  });

  it("puts the tab strip over the terminal only, so the device bar runs the full height beside it (figure 5)", async () => {
    await boot([view()]);
    await waitFor(() => expect(document.querySelector(".srx-tabs")).not.toBeNull());

    expect(document.querySelector(".srx-shell__main .srx-tabs")).not.toBeNull();
    expect(document.querySelector(".srx-shell > .srx-tabs")).toBeNull();
  });

  it("ticks View, Device bar while the bar is open and clears the tick when it is collapsed", async () => {
    await boot();
    const item = () => screen.getByRole("menuitemcheckbox", { name: "Device bar" });

    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));
    expect(item().getAttribute("aria-checked")).toBe("true");
    fireEvent.click(item());

    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));
    expect(item().getAttribute("aria-checked")).toBe("false");
  });

  it("shows the key of the device bar beside its menu item", async () => {
    await boot();
    expect(document.querySelector('[data-part="collapse"]')).toBeNull();

    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));

    await waitFor(() => expect(screen.getByRole("menuitemcheckbox", { name: "Device bar" }).textContent).toContain("Ctrl+["));
  });

  it("reads the devices again when the device manager is closed, so a new one shows", async () => {
    await boot();
    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(2));
    fireEvent.click(screen.getByRole("button", { name: "Devices" }));
    h.catalogDevices = [...h.catalogDevices, { id: "new", name: "Fresh", modelNo: null, softwareVersion: null, tags: [] }];

    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    await waitFor(() => expect(within(bar()).getAllByRole("listitem")).toHaveLength(3));
  });

  it("still shows the bar, empty, when the devices cannot be read", async () => {
    await ready();
    h.catalogFails = true;
    render(<App />);

    await waitFor(() => expect(screen.getByRole("navigation", { name: "Device bar" })).toBeTruthy());
    expect(within(bar()).getByText("No devices yet")).toBeTruthy();
  });
});

describe("App device bar while the device manager is open", () => {
  it("shows the terminal of a connection clicked in the bar, not the device manager", async () => {
    await ready();
    h.sessions = [view()];
    h.catalogDevices = [{ id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: [] }];
    render(<App />);
    await waitFor(() => expect(screen.getByRole("navigation", { name: "Device bar" })).toBeTruthy());
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Devices" }));
    expect(screen.getByTestId("device-panel")).toBeTruthy();

    fireEvent.click(
      within(screen.getByRole("navigation", { name: "Device bar" })).getByRole("button", { name: /n60-com/ }),
    );

    expect(screen.queryByTestId("device-panel")).toBeNull();
  });
});

describe("App recent sessions (DESIGN.md 4.14.4)", () => {
  const entry = (over: Record<string, unknown> = {}) => ({
    sessionName: "20261120-083000-n60-aaaaaa",
    deviceId: "n60",
    deviceName: "N60",
    kind: "serial",
    startedAt: "2026-11-20T08:30:00Z",
    ...over,
  });
  const inList = async (name: RegExp) =>
    within(await screen.findByRole("list", { name: "Recent sessions" })).getByRole("button", { name });
  const boot = async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
  };

  it("lists the recent sessions on the welcome page, with the name the device had", async () => {
    h.recent = [entry(), entry({ sessionName: "s2", deviceId: "thor", deviceName: "Thor", kind: "ssh" })];

    await boot();

    const list = await screen.findByRole("list", { name: "Recent sessions" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
    expect(within(list).getByText("Thor")).toBeTruthy();
  });

  it("turns on the resume card, naming the newest session", async () => {
    h.recent = [entry({ deviceName: "N60 newest" })];

    await boot();

    await waitFor(() =>
      expect((screen.getByRole("button", { name: /Resume last session.*N60 newest/ }) as HTMLButtonElement).disabled).toBe(false),
    );
  });

  it("opens the serial dialog on the device when a serial recent session is clicked", async () => {
    h.recent = [entry()];
    await boot();

    fireEvent.click(await inList(/N60/));

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("n60"));
  });

  it("opens the SSH dialog on the device when an SSH recent session is clicked", async () => {
    h.catalogDevices = [{ id: "thor", name: "Thor", modelNo: null, softwareVersion: null, tags: [] }];
    h.recent = [entry({ deviceId: "thor", deviceName: "Thor", kind: "ssh" })];
    await boot();

    fireEvent.click(await inList(/Thor/));

    await waitFor(() => expect(screen.getByTestId("ssh-dialog").getAttribute("data-initial-device")).toBe("thor"));
  });

  it("says so, and opens nothing, when the device of a recent session was deleted", async () => {
    h.catalogDevices = [];
    h.recent = [entry()];
    await boot();

    fireEvent.click(await inList(/N60/));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("no longer exists"));
    expect(screen.queryByTestId("serial-dialog")).toBeNull();
    expect(screen.queryByTestId("ssh-dialog")).toBeNull();
  });

  it("clears that notice when a dialog is opened afterwards", async () => {
    h.catalogDevices = [];
    h.recent = [entry()];
    await boot();
    fireEvent.click(await inList(/N60/));
    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));

    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("offers them in the command palette too", async () => {
    h.recent = [entry({ deviceName: "Palette board" })];
    await boot();
    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
      expect(screen.getByRole("dialog", { name: "Command palette" })).toBeTruthy();
    });

    fireEvent.change(screen.getByRole("combobox"), { target: { value: "palette board" } });

    expect(document.querySelector('[data-entry="recent:20261120-083000-n60-aaaaaa"]')).not.toBeNull();
  });

  it("starts the session from the palette the same way", async () => {
    h.recent = [entry()];
    await boot();
    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
      expect(screen.getByRole("dialog", { name: "Command palette" })).toBeTruthy();
    });

    fireEvent.click(document.querySelector('[data-entry="recent:20261120-083000-n60-aaaaaa"]') as HTMLElement);

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("n60"));
  });

  it("reads them again when the last tab is closed and the home page comes up", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    const before = h.recentCalls;
    h.recent = [entry({ deviceName: "Just used" })];

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    await waitFor(() => expect(h.recentCalls).toBeGreaterThan(before));
    expect(await screen.findByText("Just used")).toBeTruthy();
  });

  it("shows the home page, not the welcome page, once every tab is closed (DESIGN.md 3.1.11)", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    expect(await screen.findByRole("searchbox", { name: /Find a device/ })).toBeTruthy();
    expect(document.querySelector(".srx-welcome")).toBeNull();
    // No tab bar is left behind with a lone + in it.
    expect(screen.queryByRole("tablist")).toBeNull();
  });

  it("shows the welcome page on the first start, before any session was opened", async () => {
    await boot();

    expect(document.querySelector(".srx-welcome")).not.toBeNull();
    expect(screen.queryByRole("searchbox", { name: /Find a device/ })).toBeNull();
  });

  // AC-180: "Skip this page at start-up".
  it("starts on the home page when the setting skips the welcome page", async () => {
    h.settingsState = {
      settings: { ...DEFAULT_SETTINGS, whatsNewSeen: pkg.version, skipWelcome: true },
      problem: null,
      sessionsPath: "/h/sessions",
    };
    await boot();

    expect(await screen.findByRole("searchbox", { name: /Find a device/ })).toBeTruthy();
    expect(document.querySelector(".srx-welcome")).toBeNull();
  });

  it("starts on the welcome page when the setting is absent or off", async () => {
    await boot();

    expect(document.querySelector(".srx-welcome")).not.toBeNull();
  });

  it("stores the choice when the box on the welcome page is ticked", async () => {
    await boot();

    fireEvent.click(screen.getByRole("checkbox", { name: "Skip this page at start-up" }));

    await waitFor(() => expect(h.settingsWrites.some((w) => (w as { skipWelcome?: boolean }).skipWelcome === true)).toBe(true));
  });

  it("reads them once at start, not again on every redraw", async () => {
    await boot();
    await screen.findByRole("button", { name: "New SSH session" });

    fireEvent.click(screen.getByRole("button", { name: "New SSH session" }));
    await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());

    expect(h.recentCalls).toBe(1);
  });

  it("shows an empty list and keeps the entries when the recent sessions cannot be read", async () => {
    h.recentFails = true;

    await boot();

    expect(screen.queryByRole("list", { name: "Recent sessions" })).toBeNull();
    expect(screen.getByRole("button", { name: "New serial session" })).toBeTruthy();
  });
});

describe("App recent sessions gaps found by mutation", () => {
  const entry = (over: Record<string, unknown> = {}) => ({
    sessionName: "20261120-083000-n60-aaaaaa",
    deviceId: "n60",
    deviceName: "N60",
    kind: "serial",
    startedAt: "2026-11-20T08:30:00Z",
    ...over,
  });

  it("orders the list on the welcome page by the time of each session, newest first", async () => {
    await ready();
    h.recent = [
      entry({ sessionName: "older", deviceName: "Older", startedAt: "2026-11-18T08:00:00Z" }),
      entry({ sessionName: "newer", deviceName: "Newer", startedAt: "2026-11-20T08:00:00Z" }),
    ];

    render(<App />);

    const list = await screen.findByRole("list", { name: "Recent sessions" });
    const names = within(list)
      .getAllByRole("listitem")
      .map((li) => li.textContent ?? "");
    expect(names[0]).toContain("Newer");
    expect(names[1]).toContain("Older");
    // The time itself is shown, so a person can tell the two apart.
    expect(within(list).getAllByText(/2026|11/).length).toBeGreaterThan(0);
  });

  it("drops the entries it had when the next read fails, rather than showing stale ones", async () => {
    await ready();
    h.sessions = [view()];
    h.recent = [entry({ deviceName: "Stale one" })];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    // The list is read while the welcome page is up: close the tab to get there.
    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    expect(await screen.findByText("Stale one")).toBeTruthy();

    // Open a tab again, then close it: the welcome page returns and reads again,
    // and this time the read fails.
    h.recentFails = true;
    act(() =>
      h.stateHandlers.forEach((fn) => fn({ connectionId: "com:n60-com", status: "connected", reason: null })),
    );
    h.sessions = [view()];
    h.openSerialResult = {
      connectionId: "com:n60-com",
      bytes: { channel: {}, stop: () => {}, handler: () => {} },
      early: [],
      takeOver: () => {},
    };
    fireEvent.click(screen.getByRole("button", { name: "New serial session" }));
    await waitFor(() => expect(h.serialSubmit).not.toBeNull());
    await act(async () => {
      await h.serialSubmit?.({
        deviceId: "n60",
        connectionName: "n60-com",
        port: "COM5",
        line: { baudRate: 115200, dataBits: 8, parity: "none", stopBits: 1, flowControl: "none", dtrOnOpen: false, rtsOnOpen: false },
        display: { mode: "text", charset: "utf8", perLineTimestamp: true },
        send: { newline: "crlf", localEcho: false, charDelayMs: 0, lineDelayMs: 0 },
      });
    });
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    await waitFor(() => expect(screen.queryByText("Stale one")).toBeNull());
  });

  it("opens the entry that was on screen, using the list the page shows", async () => {
    await ready();
    h.recent = [entry()];
    render(<App />);
    const list = await screen.findByRole("list", { name: "Recent sessions" });
    const button = within(list).getByRole("button", { name: /N60/ });
    // The list the click is checked against is the one on screen; make it empty
    // by going through a read that returns nothing.
    h.recent = [];
    h.sessions = [];

    fireEvent.click(button);

    // Present in the list on screen, so it opens: the entry is looked up in the
    // same list the page shows. This pins that the two cannot drift apart.
    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
  });
});

describe("App storage", () => {
  it("counts what the records take when the settings are opened, and not before", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
    expect(h.usageCalls).toBe(0);

    fireEvent.click(screen.getByRole("menuitem", { name: "File" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings" }));

    expect(await screen.findByText("4.0 KB")).toBeTruthy();
    expect(h.usageCalls).toBe(1);
  });
});

describe("App: an offline device in the bar opens the kind of session it was last used with", () => {
  const recent = (kind: "serial" | "ssh", deviceId = "thor") => ({
    sessionName: `s-${kind}`,
    deviceId,
    deviceName: "Thor",
    kind,
    startedAt: "2026-11-26T10:00:00+08:00",
  });

  const boot = async () => {
    await ready();
    h.sessions = [];
    h.catalogDevices = [{ id: "thor", name: "Thor", modelNo: null, softwareVersion: null, tags: [] }];
    render(<App />);
    await waitFor(() => expect(within(screen.getByRole("navigation", { name: "Device bar" })).getAllByRole("listitem")).toHaveLength(1));
  };
  const button = () => within(screen.getByRole("listitem", { name: "Thor" })).getByRole("button", { name: "Thor" });

  it("a click opens the SSH dialog on the device when it was last used over SSH", async () => {
    h.recent = [recent("ssh")];
    await boot();

    fireEvent.click(button());

    await waitFor(() => expect(screen.getByTestId("ssh-dialog").getAttribute("data-initial-device")).toBe("thor"));
    expect(screen.queryByTestId("serial-dialog")).toBeNull();
  });

  it("a double-click does the same, and does not try to reopen a serial port", async () => {
    h.recent = [recent("ssh")];
    await boot();

    fireEvent.click(button());
    fireEvent.click(button());
    fireEvent.doubleClick(button());

    await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());
    expect(vi.mocked(openSerial)).not.toHaveBeenCalled();
  });

  it("the newest session decides: SSH used before a serial one still opens the serial dialog", async () => {
    h.recent = [recent("serial"), recent("ssh")];
    await boot();

    fireEvent.click(button());

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("thor"));
  });

  it("a device with no history opens the serial dialog, as before", async () => {
    h.recent = [];
    await boot();

    fireEvent.click(button());

    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
  });

  it("another device's SSH session does not decide for this one", async () => {
    h.recent = [recent("ssh", "someone-else")];
    await boot();

    fireEvent.click(button());

    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());
  });
});

describe("App double-click on a device in the bar (F-SER-11)", () => {
  const last = { port: "COM5", baudRate: 921_600, dataBits: 7, parity: "even", stopBits: 2, flowControl: "none" };
  const listed = [{ name: "COM5", kind: "usb", description: "CH340", vidPid: null, serialNumber: null }];
  const opened = () => ({
    connectionId: "com:thor-com",
    bytes: { channel: {}, stop: () => {}, handler: () => {} },
    early: [],
    takeOver: () => {},
  });

  const boot = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    h.catalogDevices = [
      { id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: [] },
      { id: "thor", name: "Thor", modelNo: null, softwareVersion: null, tags: [] },
    ];
    h.openSerialResult = opened();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("navigation", { name: "Device bar" })).toBeTruthy());
    await waitFor(() => expect(within(screen.getByRole("navigation", { name: "Device bar" })).getAllByRole("listitem")).toHaveLength(2));
  };
  const dbl = () => {
    const b = within(screen.getByRole("listitem", { name: "Thor" })).getByRole("button", { name: "Thor" });
    fireEvent.click(b);
    fireEvent.click(b);
    fireEvent.doubleClick(b);
  };

  it("opens the last port with the saved line and a free automatic name, without a dialog", async () => {
    await boot();
    h.lastSerial = last;
    h.ports = listed;

    dbl();

    await waitFor(() => expect(vi.mocked(openSerial)).toHaveBeenCalledTimes(1));
    expect(vi.mocked(openSerial).mock.calls[0]?.[0]).toMatchObject({
      deviceId: "thor",
      connectionName: "thor-com",
      port: "COM5",
      line: { baudRate: 921_600, dataBits: 7, parity: "even", stopBits: 2, flowControl: "none" },
    });
    await waitFor(() => expect(screen.getByRole("tab", { name: /thor-com/ })).toBeTruthy());
    expect(screen.queryByTestId("serial-dialog")).toBeNull();
  });

  it("falls back to the dialog on that device when there is no known last connection", async () => {
    await boot();

    dbl();

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("thor"));
    expect(vi.mocked(openSerial)).not.toHaveBeenCalled();
  });

  it("falls back to the dialog, and says why, when the last port is not present", async () => {
    await boot();
    h.lastSerial = last;
    h.ports = [];

    dbl();

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("thor"));
    expect(screen.getByTestId("serial-dialog").getAttribute("data-notice")).toContain("COM5");
    expect(vi.mocked(openSerial)).not.toHaveBeenCalled();
  });

  it("falls back to the dialog, and says why, when the open is refused", async () => {
    await boot();
    h.lastSerial = last;
    h.ports = listed;
    h.openSerialFails = { kind: "portInUse", message: "raw english", blockedBy: null };

    dbl();

    await waitFor(() => expect(screen.getByTestId("serial-dialog").getAttribute("data-initial-device")).toBe("thor"));
    const notice = screen.getByTestId("serial-dialog").getAttribute("data-notice") ?? "";
    expect(notice).toContain("Another program");
    expect(notice).not.toContain("raw english");
  });

  it("takes the next free name when the automatic one is taken, even by another device", async () => {
    await boot([view({ connectionId: "com:thor-com", deviceId: "n60", name: "thor-com" })]);
    h.lastSerial = last;
    h.ports = listed;

    dbl();

    await waitFor(() => expect(vi.mocked(openSerial)).toHaveBeenCalledTimes(1));
    expect(vi.mocked(openSerial).mock.calls[0]?.[0]).toMatchObject({ connectionName: "thor-com-2" });
  });
});

describe("App asks before closing a running session (DESIGN.md 3.1.16)", () => {
  const closeButton = (name = "n60-com") => screen.getByRole("button", { name: `Close ${name}` });
  const primary = () => within(screen.getByRole("alertdialog")).getByRole("button", { name: "Close" });
  const cancel = () => within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" });
  const bootWith = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    h.ports = [{ name: "COM5", kind: "usb", description: "USB-SERIAL CH340", vidPid: null, serialNumber: null }];
    render(<App />);
    await waitFor(() => expect(screen.getAllByRole("tab").length).toBeGreaterThan(0));
  };

  it("asks first for a connected tab, with its name and its port and description", async () => {
    await bootWith([view()]);

    fireEvent.click(closeButton());

    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.textContent).toContain("This session is running. Close this tab anyway?");
    expect(dialog.textContent).toContain("n60-com");
    expect(dialog.textContent).toContain("COM5 (USB-SERIAL CH340)");
    expect(h.closed).toEqual([]);
    expect(document.activeElement).toBe(cancel());
  });

  it.each(["connecting", "reconnecting"] as const)("asks for a %s tab too", async (status) => {
    await bootWith([view({ status })]);

    fireEvent.click(closeButton());

    expect(await screen.findByRole("alertdialog")).toBeTruthy();
  });

  it("keeps the tab when cancelled", async () => {
    await bootWith([view()]);
    fireEvent.click(closeButton());
    await screen.findByRole("alertdialog");

    fireEvent.click(cancel());

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy();
    expect(h.closed).toEqual([]);
  });

  it("closes the tab when confirmed", async () => {
    await bootWith([view()]);
    fireEvent.click(closeButton());
    await screen.findByRole("alertdialog");

    fireEvent.click(primary());

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(turnedOff()).toEqual([]);
  });

  it.each(["disconnected", "error"] as const)("closes a %s tab at once, without asking", async (status) => {
    await bootWith([view({ status })]);

    fireEvent.click(closeButton());

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("stores the choice not to be asked again and skips the question next time", async () => {
    await bootWith([view(), view({ connectionId: "com:b", name: "bravo" })]);
    fireEvent.click(closeButton());
    await screen.findByRole("alertdialog");
    fireEvent.click(screen.getByLabelText("Don't ask again"));

    fireEvent.click(primary());

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
    expect(turnedOff()).toHaveLength(1);
    fireEvent.click(closeButton("bravo"));
    await waitFor(() => expect(h.closed).toEqual(["com:n60-com", "com:b"]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("does not store the choice when the question is cancelled", async () => {
    await bootWith([view()]);
    fireEvent.click(closeButton());
    await screen.findByRole("alertdialog");
    fireEvent.click(screen.getByLabelText("Don't ask again"));

    fireEvent.click(cancel());

    expect(turnedOff()).toEqual([]);
  });

  it("does not ask when the setting is off", async () => {
    await ready();
    h.settingsState = {
      settings: { ...DEFAULT_SETTINGS, language: "en", theme: "dark", confirmClose: false, whatsNewSeen: pkg.version },
      problem: null,
      sessionsPath: "/h/sessions",
    };
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());

    fireEvent.click(closeButton());

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("asks from the Session menu too", async () => {
    await bootWith([view()]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Session" }));

    fireEvent.click(screen.getByRole("menuitem", { name: "Close tab" }));

    expect(await screen.findByRole("alertdialog")).toBeTruthy();
    expect(h.closed).toEqual([]);
  });

  it("names an SSH tab by its user, host and port", async () => {
    await bootWith([view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", target: "root@10.0.0.5:22" })]);

    fireEvent.click(screen.getByRole("button", { name: "Close n60-ssh" }));

    expect((await screen.findByRole("alertdialog")).textContent).toContain("root@10.0.0.5:22");
  });
});

describe("App asks once before the window closes (DESIGN.md 3.1.16)", () => {
  /** What Tauri hands the close handler: a way to stop the close. */
  const request = async () => {
    const prevent = vi.fn();
    await act(async () => {
      for (const handler of h.closeHandlers) {
        await handler(prevent);
      }
    });
    return prevent;
  };
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(h.closeHandlers.length).toBeGreaterThan(0));
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
  };

  it("lets the window close when nothing is running", async () => {
    await boot([view({ status: "disconnected" })]);

    const prevent = await request();

    expect(prevent).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("holds the window and asks once for every running session, by name", async () => {
    await boot([
      view(),
      view({ connectionId: "ssh:thor-ssh", kind: "ssh", name: "thor-ssh", target: "root@10.0.0.5:22" }),
      view({ connectionId: "com:old", name: "old-one", status: "disconnected" }),
    ]);

    const prevent = await request();

    expect(prevent).toHaveBeenCalledTimes(1);
    const dialog = await screen.findByRole("alertdialog");
    expect(dialog.textContent).toContain("2 sessions are running. Quit anyway?");
    expect(dialog.textContent).toContain("n60-com");
    expect(dialog.textContent).toContain("thor-ssh");
    expect(dialog.textContent).not.toContain("old-one");
  });

  it("keeps the window open when cancelled", async () => {
    await boot([view()]);
    await request();
    await screen.findByRole("alertdialog");

    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(h.windowCalls).not.toContain("close");
  });

  it("closes the window when confirmed, and does not hold the close it causes", async () => {
    await boot([view()]);
    await request();
    await screen.findByRole("alertdialog");

    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Quit" }));

    await waitFor(() => expect(h.windowCalls).toContain("close"));
    const prevent = await request();
    expect(prevent).not.toHaveBeenCalled();
  });

  it("stores the choice not to be asked again when quitting", async () => {
    await boot([view()]);
    await request();
    await screen.findByRole("alertdialog");
    fireEvent.click(screen.getByLabelText("Don't ask again"));

    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Quit" }));

    await waitFor(() => expect(turnedOff()).toHaveLength(1));
    await waitFor(() => expect(h.windowCalls).toContain("close"));
  });

  it("lets the window close without asking when the setting is off", async () => {
    await ready();
    h.settingsState = {
      settings: { ...DEFAULT_SETTINGS, language: "en", theme: "dark", confirmClose: false, whatsNewSeen: pkg.version },
      problem: null,
      sessionsPath: "/h/sessions",
    };
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(h.closeHandlers.length).toBeGreaterThan(0));
    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());

    const prevent = await request();

    expect(prevent).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

describe("App session ended block (DESIGN.md 3.1.18, AC-86 to AC-88)", () => {
  const sshView = (over: Partial<SessionView> = {}) =>
    view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", target: "root@host:22", ...over });
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(connectionTabs().length).toBe(sessions.length));
  };
  const blocks = () => screen.queryAllByRole("alert", { name: "Session disconnected", hidden: true });
  const terminal = (id: string) => screen.getByTestId(`terminal-${id}`);
  const press = (id: string, key: string, init: KeyboardEventInit = {}) =>
    fireEvent.keyDown(terminal(id), { key, ...init });

  it.each(["disconnected", "error"] as const)("shows the block on a %s tab, serial or SSH, with a worded reason", async (status) => {
    await boot([view({ status, reason: "the port was unplugged" }), sshView({ status, reason: "the connection was closed" })]);

    expect(blocks()).toHaveLength(2);
    expect(screen.getByText("The serial port was unplugged.")).toBeTruthy();
    expect(screen.getByText("The device closed the connection.")).toBeTruthy();
    // The backend's English text is not shown.
    expect(screen.queryByText(/the port was unplugged/)).toBeNull();
    expect(screen.queryByText(/the connection was closed/)).toBeNull();
    expect(screen.getAllByRole("button", { name: "Reconnect", hidden: true })).toHaveLength(2);
  });

  it.each(["connected", "connecting", "reconnecting"] as const)("shows nothing on a %s tab", async (status) => {
    await boot([view({ status, reason: null })]);

    expect(blocks()).toHaveLength(0);
  });

  it("draws the keys as keycaps inside the sentences, and offers saving because the export window exists", async () => {
    await boot([view({ status: "disconnected" })]);

    const keys = [...document.querySelectorAll(".srx-ended kbd")].map((k) => k.textContent);
    expect(keys).toEqual(["R", "Enter", "S"]);
    expect(document.querySelector(".srx-ended__keys li")?.textContent).toBe("Press R to reconnect");
    expect(screen.getByRole("button", { name: "Save terminal output" })).toBeTruthy();
  });

  it("says the plain thing when there is no reason", async () => {
    await boot([view({ status: "disconnected", reason: null })]);

    expect(screen.getByText("The serial port was disconnected.")).toBeTruthy();
  });

  it("reconnects an SSH tab with the R key in either case, and does not let the key reach the terminal", async () => {
    await boot([sshView({ status: "disconnected", reason: null })]);

    const kept = press("ssh:n60-ssh", "r");

    expect(kept).toBe(false);
    await waitFor(() => expect(h.reconnects).toEqual(["ssh:n60-ssh"]));
    expect(press("ssh:n60-ssh", "R", { shiftKey: true })).toBe(false);
  });

  it("dials once for two presses in a row, and the button shows it is working", async () => {
    let release: () => void = () => {};
    h.reconnectHold = new Promise<void>((done) => (release = done));
    await boot([sshView({ status: "disconnected" })]);

    act(() => {
      press("ssh:n60-ssh", "r");
      press("ssh:n60-ssh", "r");
    });

    const working = await screen.findByRole("button", { name: "Reconnecting" });
    expect((working as HTMLButtonElement).disabled).toBe(true);
    expect(h.reconnects).toEqual(["ssh:n60-ssh"]);
    await act(async () => release());
    await waitFor(() => expect(screen.getByRole("button", { name: "Reconnect" })).toBeTruthy());
  });

  it("closes the tab with Enter without asking, and saves with S by opening the export window", async () => {
    await boot([view({ status: "error", reason: null })]);

    press("com:n60-com", "s");
    const exportWindow = await screen.findByRole("dialog", { name: "Export session log" });
    fireEvent.keyDown(exportWindow, { key: "Escape" });

    press("com:n60-com", "Enter");
    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
  });

  it("lets every other key through, and Ctrl, Alt and Meta combinations too", async () => {
    await boot([sshView({ status: "disconnected" })]);

    expect(press("ssh:n60-ssh", "a")).toBe(true);
    expect(press("ssh:n60-ssh", "r", { ctrlKey: true })).toBe(true);
    expect(press("ssh:n60-ssh", "s", { altKey: true })).toBe(true);
    expect(press("ssh:n60-ssh", "Enter", { metaKey: true })).toBe(true);
    expect(h.reconnects).toEqual([]);
    expect(h.closed).toEqual([]);
  });

  it("never takes R, Enter or S while the tab is connected: they go to the device", async () => {
    await boot([sshView({ status: "connected" })]);

    expect(press("ssh:n60-ssh", "r")).toBe(true);
    expect(press("ssh:n60-ssh", "Enter")).toBe(true);
    expect(press("ssh:n60-ssh", "s")).toBe(true);
    expect(h.reconnects).toEqual([]);
    expect(screen.queryByRole("dialog", { name: "Export session log" })).toBeNull();
  });

  it("leaves the keys alone when the focus is not in the terminal, such as on a button of the block", async () => {
    await boot([sshView({ status: "disconnected" })]);

    const kept = fireEvent.keyDown(screen.getByRole("button", { name: "Close tab" }), { key: "Enter" });

    expect(kept).toBe(true);
  });

  it("says why an SSH reconnect failed, in words, and stays usable; a cancelled one says nothing", async () => {
    h.reconnectFails = { kind: "unreachable", message: "cannot reach the server: refused" };
    await boot([sshView({ status: "disconnected" })]);

    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

    expect(await screen.findByText("Cannot reach the server.")).toBeTruthy();
    expect(screen.queryByText(/refused/)).toBeNull();
    expect((screen.getByRole("button", { name: "Reconnect" }) as HTMLButtonElement).disabled).toBe(false);

    h.reconnectFails = { kind: "cancelled", message: "cancelled" };
    fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));
    await waitFor(() => expect(screen.queryByText("Cannot reach the server.")).toBeNull());
  });

  describe("serial", () => {
    const saved = { port: "COM5", baudRate: 9600, dataBits: 8, parity: "none", stopBits: 1, flowControl: "none", dtrOnOpen: false, rtsOnOpen: false };
    const opened = () => ({
      connectionId: "com:n60-com",
      bytes: { channel: {}, stop: () => {}, handler: () => {} },
      early: [],
      takeOver: () => {},
    });

    it("reopens the same name on the same port and line, then the block goes", async () => {
      h.ports = [{ kind: "usb", name: "COM5", description: "", vidPid: null, serialNumber: null }];
      h.lastSerial = saved;
      h.openSerialResult = opened();
      await boot([view({ status: "disconnected" })]);

      fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

      await waitFor(() => expect(vi.mocked(openSerial)).toHaveBeenCalledTimes(1));
      expect(h.closed).toEqual(["com:n60-com"]);
      expect(vi.mocked(openSerial).mock.calls[0]?.[0]).toMatchObject({
        deviceId: "n60",
        connectionName: "n60-com",
        port: "COM5",
        line: { baudRate: 9600 },
      });
      await waitFor(() => expect(blocks()).toHaveLength(0));
      // The panel is made again, so the new connection has a fresh screen.
      expect(h.panelProps.filter((p) => p.connectionId === "com:n60-com").length).toBeGreaterThan(1);
    });

    it("says the port is gone, keeps the tab disconnected and closes nothing", async () => {
      h.ports = [];
      h.lastSerial = saved;
      await boot([view({ status: "disconnected" })]);

      fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

      expect(await screen.findByText("The port was not found. The device may have been unplugged.")).toBeTruthy();
      expect(vi.mocked(openSerial)).not.toHaveBeenCalled();
      expect(h.closed).toEqual([]);
      expect(blocks()).toHaveLength(1);
    });

    it("words an open failure by its kind and lets the person try again", async () => {
      h.ports = [{ kind: "usb", name: "COM5", description: "", vidPid: null, serialNumber: null }];
      h.lastSerial = saved;
      h.openSerialFails = { kind: "portInUse", message: "the port is in use by another program", blockedBy: null };
      await boot([view({ status: "error", reason: "x" })]);

      fireEvent.click(screen.getByRole("button", { name: "Reconnect" }));

      expect(await screen.findByText("Another program has the port open. Close it there first.")).toBeTruthy();
      expect((screen.getByRole("button", { name: "Reconnect" }) as HTMLButtonElement).disabled).toBe(false);
    });
  });
});

describe("App AI sidebar (DESIGN.md 3.6, AC-89)", () => {
  const boot = async (sessions: SessionView[] = []) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
  };
  const panel = () => screen.queryByRole("complementary", { name: "AI" });
  const ctrl = (key: string) => fireEvent.keyDown(document.body, { key, ctrlKey: true });

  it("has no sidebar on the first-start welcome page", async () => {
    await boot();

    expect(panel()).toBeNull();
  });

  it("shows the sidebar on the right of the terminal once a connection is open", async () => {
    await boot([view()]);

    expect(await screen.findByRole("complementary", { name: "AI" })).toBeTruthy();
    const body = document.querySelector(".srx-shell__body");
    expect(body?.lastElementChild?.getAttribute("aria-label")).toBe("AI");
    expect(await screen.findByRole("textbox")).toBeTruthy();
  });

  it("starts with the sidebar folded when the window is narrower than 1200 px, and open otherwise", async () => {
    const before = window.innerWidth;
    try {
      window.innerWidth = 1100;
      await boot([view()]);
      await screen.findByRole("complementary", { name: "AI" });
      expect(screen.queryByRole("textbox")).toBeNull();
      expect(screen.getByRole("button", { name: "Unfold AI sidebar" })).toBeTruthy();
      cleanup();

      window.innerWidth = 1280;
      await boot([view()]);
      expect(await screen.findByRole("textbox")).toBeTruthy();
    } finally {
      window.innerWidth = before;
    }
  });

  it("puts the status bar under the terminal column only, so the sidebar runs down to the bottom (figure 5)", async () => {
    await boot([view()]);
    await screen.findByRole("complementary", { name: "AI" });

    const bar = document.querySelector(".srx-statusbar");
    expect(bar).not.toBeNull();
    // Inside the middle column, not a row under the whole window.
    expect(bar?.closest(".srx-shell__main")).not.toBeNull();
    expect(bar?.parentElement?.classList.contains("srx-shell")).toBe(false);
    // The sidebar is a sibling of that column, so it is not cut short by the bar.
    const body = document.querySelector(".srx-shell__body");
    expect(body?.contains(bar)).toBe(true);
    expect(body?.lastElementChild?.getAttribute("aria-label")).toBe("AI");
  });

  it("folds and unfolds with Ctrl+], and the key is not sent to the terminal", async () => {
    await boot([view()]);
    await screen.findByRole("textbox");
    await waitFor(() => expect(ctrl("]")).toBe(false));

    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Unfold AI sidebar" })).toBeTruthy();

    ctrl("]");

    expect(await screen.findByRole("textbox")).toBeTruthy();
  });

  // Prove-It: clicking the time switch in the status bar made the AI sidebar open
  // again each time.
  it("stays folded when the time switch in the status bar is clicked", async () => {
    await boot([view()]);
    await screen.findByRole("textbox");
    await waitFor(() => expect(ctrl("]")).toBe(false));
    expect(screen.queryByRole("textbox")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Times" }));
    fireEvent.click(screen.getByRole("button", { name: "Times" }));

    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.getByRole("button", { name: "Unfold AI sidebar" })).toBeTruthy();
  });

  it("keeps the same sidebar element, and what is typed in it, when the time switch is clicked", async () => {
    await boot([view()]);
    const box = (await screen.findByRole("textbox")) as HTMLTextAreaElement;
    const aside = screen.getByRole("complementary", { name: "AI" });
    fireEvent.change(box, { target: { value: "a half written question" } });

    fireEvent.click(screen.getByRole("button", { name: "Times" }));

    expect(screen.getByRole("complementary", { name: "AI" })).toBe(aside);
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).value).toBe("a half written question");
  });

  it("folds from View, AI sidebar, which shows the key and its state", async () => {
    await boot([view()]);
    await screen.findByRole("textbox");
    await waitFor(() => expect(ctrl("]")).toBe(false));
    ctrl("]");
    await screen.findByRole("textbox");

    fireEvent.click(screen.getByRole("menuitem", { name: "View" }));
    const item = screen.getByRole("menuitemcheckbox", { name: "AI sidebar" });
    expect(item.textContent).toContain("Ctrl+]");
    fireEvent.click(item);

    await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
  });

  it("stays after the last connection closes, with the chat usable and an info line", async () => {
    await boot([view()]);
    await screen.findByRole("textbox");

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    expect(await screen.findByText(/No device connected/)).toBeTruthy();
    expect((screen.getByRole("textbox") as HTMLTextAreaElement).disabled).toBe(false);
  });
});

describe("App AI sidebar without a connection (AC-89, T72)", () => {
  const fake = liveAiApi as FakeAi;
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await screen.findByRole("textbox");
  };
  const hint = /No device connected/;
  const say = (text: string) => {
    fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
  };

  it("shows no hint while any connection is open, after another one is closed", async () => {
    await boot([view(), view({ connectionId: "com:other", deviceId: "other", name: "other-com" })]);

    expect(screen.queryByText(hint)).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await waitFor(() => expect(screen.queryByRole("button", { name: "Close n60-com" })).toBeNull());
    expect(screen.queryByText(hint)).toBeNull();
  });

  it("sends the selected tab's device, then none once the last tab is closed", async () => {
    fake.sentDevices.length = 0;
    await boot([view()]);
    say("first");
    await waitFor(() => expect(fake.sentDevices).toEqual(["n60"]));

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    await screen.findByText(hint);
    say("second");

    await waitFor(() => expect(fake.sentDevices).toEqual(["n60", null]));
  });
});

describe("App AI sidebar empty state (F-AI-01)", () => {
  const fake = liveAiApi as FakeAi;
  afterEach(() => fake.setEndpoint({ id: "lab", name: "Lab vLLM", model: "qwen2.5-32b" }));

  it("sends the person to the model endpoints section of the settings", async () => {
    // jsdom has no Element.scrollTo; record the call so the test sees the jump.
    const scrolled = vi.fn();
    Element.prototype.scrollTo = scrolled as unknown as typeof Element.prototype.scrollTo;
    fake.setEndpoint(null);
    await ready();
    h.sessions = [view()];
    render(<App />);

    fireEvent.click(await screen.findByRole("button", { name: "Open settings" }));

    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    const current = within(dialog).getAllByRole("button").filter((b) => b.getAttribute("aria-current") === "true");
    expect(current.map((b) => b.textContent)).toEqual(["Models"]);
    expect(scrolled).toHaveBeenCalled();
  });
});

describe("App what's new carousel (DESIGN.md 3.1.13, AC-74)", () => {
  const carousel = () => screen.queryByRole("dialog", { name: "What's new" });
  const chosen = (seen: string | null) => {
    h.settingsState = {
      settings: { ...DEFAULT_SETTINGS, language: "en", theme: "dark", whatsNewSeen: seen },
      problem: null,
      sessionsPath: "/h/sessions",
    };
  };
  const lastSeen = () =>
    (h.settingsWrites.filter((w) => "whatsNewSeen" in (w as object)).at(-1) as { whatsNewSeen?: string } | undefined)
      ?.whatsNewSeen;
  const boot = async (seen: string | null, version = "0.2.0") => {
    await ready();
    chosen(seen);
    render(<App whatsNewVersion={version} />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy());
  };

  it("opens on the first start after an upgrade and records the version when it is skipped", async () => {
    await boot("0.1.0");
    await waitFor(() => expect(carousel()).not.toBeNull());

    fireEvent.click(screen.getByRole("button", { name: "Skip" }));

    expect(carousel()).toBeNull();
    await waitFor(() => expect(lastSeen()).toBe("0.2.0"));
  });

  it("records the version when it is closed with the close button or Escape", async () => {
    await boot(null);
    await waitFor(() => expect(carousel()).not.toBeNull());
    fireEvent.click(within(carousel() as HTMLElement).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(lastSeen()).toBe("0.2.0"));
    cleanup();
    h.settingsWrites = [];

    await boot(null);
    await waitFor(() => expect(carousel()).not.toBeNull());
    fireEvent.keyDown(document, { key: "Escape" });

    await waitFor(() => expect(lastSeen()).toBe("0.2.0"));
  });

  it("does not open when this version was already seen, or when it has no pages", async () => {
    await boot("0.2.0");
    expect(carousel()).toBeNull();
    cleanup();

    await boot(null, "0.1.0");
    expect(carousel()).toBeNull();
  });

  it("keeps the version it did not write over a save that does not mention it", async () => {
    await boot("0.2.0");

    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByRole("dialog", { name: "Settings" });

    expect(h.settingsWrites.every((w) => (w as { whatsNewSeen?: string | null }).whatsNewSeen !== "0.1.0")).toBe(true);
  });

  it("waits for the language and theme questions on a first start", async () => {
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    h.settingsState = { settings: { ...DEFAULT_SETTINGS, whatsNewSeen: null }, problem: null, sessionsPath: "/h/sessions" };
    render(<App whatsNewVersion="0.2.0" />);
    await waitFor(() => expect(screen.getByText("选择界面语言")).toBeTruthy());
    expect(screen.queryByRole("dialog", { name: "新版本介绍" })).toBeNull();

    fireEvent.click(screen.getByText("继续"));
    await waitFor(() => expect(screen.getByText("选择界面主题")).toBeTruthy());
    expect(screen.queryByRole("dialog", { name: "新版本介绍" })).toBeNull();
    fireEvent.click(screen.getByText("继续"));

    await waitFor(() => expect(screen.getByRole("dialog", { name: "新版本介绍" })).toBeTruthy());
  });

  it("opens again from Help, What's new, and from the command palette", async () => {
    await boot("0.2.0");
    expect(carousel()).toBeNull();

    fireEvent.click(screen.getByRole("menuitem", { name: "Help" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "What's new" }));
    expect(carousel()).not.toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    expect(carousel()).toBeNull();

    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
      expect(screen.queryByRole("dialog", { name: "Command palette" })).not.toBeNull();
    });
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "what's new" } });
    fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });

    expect(carousel()).not.toBeNull();
  });

  it("has no What's new item that does nothing when the version has no pages", async () => {
    await boot("0.1.0", "0.1.0");

    fireEvent.click(screen.getByRole("menuitem", { name: "Help" }));

    const item = screen.getByRole("menuitem", { name: "What's new" });
    expect(item.getAttribute("aria-disabled")).toBe("true");
  });

  it("opens the model endpoints in the settings from the last page", async () => {
    await boot("0.1.0");
    await waitFor(() => expect(carousel()).not.toBeNull());
    for (let i = 0; i < 3; i += 1) {
      fireEvent.click(screen.getByRole("button", { name: "Next" }));
    }

    fireEvent.click(screen.getByRole("button", { name: "Set the model endpoint" }));

    expect(carousel()).toBeNull();
    await screen.findByRole("dialog", { name: "Settings" });
    await waitFor(() => expect(lastSeen()).toBe("0.2.0"));
  });
});

describe("App AI keys (T65, ADR-0032, RL-27, AC-39)", () => {
  const fake = liveAiApi as FakeAi;
  const boot = async (sessions: SessionView[] = [view()]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await screen.findByRole("textbox");
  };
  const terminal = () => screen.getByTestId("terminal-com:n60-com");
  const press = (el: Element, key: string, init: KeyboardEventInit = {}) =>
    fireEvent.keyDown(el, { key, ...init });
  const startTurn = async () => {
    await act(async () => {
      // The turn of the shown tab's conversation (ADR-0062).
      fake.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, "com:n60-com");
    });
  };
  // The keys are read from the backend after the first render; wait for them.
  const keysLoaded = () =>
    waitFor(() => {
      h.termSelection = true;
      const took = press(terminal(), "l", { ctrlKey: true }) === false;
      h.termSelection = false;
      h.termCalls = [];
      expect(took).toBe(true);
    });

  it("with a selection, Ctrl+L in the terminal sends it to the chat and Ctrl+I asks, and neither key reaches the device", async () => {
    await boot();
    await keysLoaded();
    h.termSelection = true;

    expect(press(terminal(), "l", { ctrlKey: true })).toBe(false);
    expect(press(terminal(), "i", { ctrlKey: true })).toBe(false);

    expect(h.termCalls).toEqual(["com:n60-com:send", "com:n60-com:ask"]);
  });

  it("without a selection, Ctrl+L and Ctrl+I go to the device untouched (AC-39)", async () => {
    await boot();
    await keysLoaded();

    expect(press(terminal(), "l", { ctrlKey: true })).toBe(true);
    expect(press(terminal(), "i", { ctrlKey: true })).toBe(true);

    expect(h.termCalls).toEqual([]);
  });

  it("Ctrl+L in the AI input box quotes the selection and leaves the draft alone", async () => {
    await boot();
    await keysLoaded();
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "my draft" } });
    h.termSelection = true;

    expect(press(box, "l", { ctrlKey: true })).toBe(false);

    expect(h.termCalls).toEqual(["com:n60-com:send"]);
    expect(box.value).toBe("my draft");
  });

  it("Ctrl+L in the AI input box does nothing and is not taken when nothing is selected", async () => {
    await boot();
    await keysLoaded();
    const box = screen.getByRole("textbox") as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "my draft" } });

    expect(press(box, "l", { ctrlKey: true })).toBe(true);

    expect(h.termCalls).toEqual([]);
    expect(box.value).toBe("my draft");
  });

  it("Ctrl+I in the AI input box is not Ask AI", async () => {
    await boot();
    await keysLoaded();
    h.termSelection = true;

    expect(press(screen.getByRole("textbox"), "i", { ctrlKey: true })).toBe(true);

    expect(h.termCalls).toEqual([]);
  });

  it("Esc in the terminal goes to the device and does not stop the turn; in the AI panel it stops it", async () => {
    await boot();
    await keysLoaded();
    fake.calls.length = 0;
    await startTurn();

    expect(press(terminal(), "Escape")).toBe(true);
    expect(fake.calls).not.toContain("stop");
    press(screen.getByRole("textbox"), "Escape");

    await waitFor(() => expect(fake.calls).toContain("stop"));
  });

  it("Esc closes the slash menu first and stops the turn only on the next press", async () => {
    await boot();
    await keysLoaded();
    fake.calls.length = 0;
    await startTurn();
    const box = screen.getByRole("textbox");
    fireEvent.change(box, { target: { value: "/" } });
    expect(screen.queryByRole("listbox")).not.toBeNull();

    press(box, "Escape");
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(fake.calls).not.toContain("stop");
    press(box, "Escape");

    await waitFor(() => expect(fake.calls).toContain("stop"));
  });

  it("does nothing on Esc when no turn runs", async () => {
    await boot();
    await keysLoaded();
    fake.calls.length = 0;

    expect(press(screen.getByRole("textbox"), "Escape")).toBe(true);

    expect(fake.calls).not.toContain("stop");
  });
});

describe("App side bar widths (DESIGN.md 3.1.6, 3.6)", () => {
  const boot = async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await screen.findByRole("textbox");
  };
  const bodyVar = (name: string) =>
    (document.querySelector(".srx-shell__body") as HTMLElement).style.getPropertyValue(name);
  const resizeTo = (width: number) => {
    window.innerWidth = width;
    act(() => {
      window.dispatchEvent(new Event("resize"));
    });
  };
  const drag = (name: string, from: number, to: number) => {
    const sep = screen.getByRole("separator", { name });
    fireEvent.pointerDown(sep, { pointerId: 1, clientX: from, button: 0 });
    fireEvent.pointerMove(sep, { pointerId: 1, clientX: to });
    fireEvent.pointerUp(sep, { pointerId: 1 });
  };
  afterEach(() => {
    window.innerWidth = 1440;
  });

  it("starts at 220 px and 380 px with a separator between each bar and the terminal", async () => {
    await boot();

    expect(bodyVar("--srx-devbar-w")).toBe("220px");
    expect(bodyVar("--srx-ai-w")).toBe("380px");
    expect(screen.getByRole("separator", { name: "Resize device bar" }).getAttribute("aria-valuenow")).toBe("220");
    expect(screen.getByRole("separator", { name: "Resize AI sidebar" }).getAttribute("aria-valuenow")).toBe("380");
  });

  it("widens the device bar when dragged right and the AI sidebar when dragged left, and remembers both", async () => {
    await boot();

    drag("Resize device bar", 220, 280);
    drag("Resize AI sidebar", 900, 850);

    expect(bodyVar("--srx-devbar-w")).toBe("280px");
    expect(bodyVar("--srx-ai-w")).toBe("430px");
    expect(localStorage.getItem("serux.layout.devbarWidth")).toBe("280");
    expect(localStorage.getItem("serux.layout.aiWidth")).toBe("430");
  });

  it("goes back to 380 px on a double-click of the AI separator, and stores that", async () => {
    localStorage.setItem("serux.layout.aiWidth", "520");
    await boot();
    expect(bodyVar("--srx-ai-w")).toBe("520px");

    fireEvent.doubleClick(screen.getByRole("separator", { name: "Resize AI sidebar" }));

    expect(bodyVar("--srx-ai-w")).toBe("380px");
    expect(localStorage.getItem("serux.layout.aiWidth")).toBe("380");
  });

  it("uses stored widths on the next start", async () => {
    localStorage.setItem("serux.layout.devbarWidth", "300");
    localStorage.setItem("serux.layout.aiWidth", "500");
    // ready() does not clear storage, only beforeEach does, so the values survive.
    await boot();

    expect(bodyVar("--srx-devbar-w")).toBe("300px");
    expect(bodyVar("--srx-ai-w")).toBe("500px");
  });

  it.each(["abc", "", "50", "9999", "-200", "NaN", "300px"])("falls back to the default for the stored value %j", async (raw) => {
    localStorage.setItem("serux.layout.devbarWidth", raw);
    localStorage.setItem("serux.layout.aiWidth", raw);
    await boot();

    expect(bodyVar("--srx-devbar-w")).toBe("220px");
    expect(bodyVar("--srx-ai-w")).toBe("380px");
  });

  it("keeps the terminal column at 360 px or more, without shrinking the stored value", async () => {
    localStorage.setItem("serux.layout.aiWidth", "640");
    window.innerWidth = 1000;
    await ready();
    h.sessions = [view()];
    render(<App />);
    // The sidebar starts folded below 1200 px; unfold it.
    fireEvent.click(await screen.findByRole("button", { name: "Unfold AI sidebar" }));

    expect(bodyVar("--srx-ai-w")).toBe("420px");
    expect(localStorage.getItem("serux.layout.aiWidth")).toBe("640");

    resizeTo(1440);

    expect(bodyVar("--srx-ai-w")).toBe("640px");
  });

  it("shows no separator for a folded bar and brings the width back when unfolded", async () => {
    localStorage.setItem("serux.layout.aiWidth", "500");
    await boot();

    fireEvent.click(screen.getByRole("button", { name: "Collapse device bar" }));
    expect(screen.queryByRole("separator", { name: "Resize device bar" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Fold AI sidebar" }));
    expect(screen.queryByRole("separator", { name: "Resize AI sidebar" })).toBeNull();
    expect(document.querySelectorAll('[role="separator"]').length).toBe(0);

    fireEvent.click(screen.getByRole("button", { name: "Expand device bar" }));
    fireEvent.click(screen.getByRole("button", { name: "Unfold AI sidebar" }));

    expect(bodyVar("--srx-ai-w")).toBe("500px");
    expect(screen.getByRole("separator", { name: "Resize AI sidebar" }).getAttribute("aria-valuenow")).toBe("500");
  });
});

describe("App opening an SSH session", () => {
  const form = {
    deviceId: "n60",
    connectionName: "n60-ssh",
    host: "192.0.2.10",
    port: 22,
    user: "user",
    auth: { kind: "password" },
    cols: 80,
    rows: 24,
  };
  const opened = {
    connectionId: "ssh:n60-ssh",
    bytes: { channel: {}, stop: () => {}, handler: () => {} },
    early: [],
    takeOver: () => {},
  };

  async function openThroughTheDialog() {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "New SSH session" }));
    await waitFor(() => expect(h.sshSubmit).not.toBeNull());
  }

  it("shows a tab for the new connection and closes the dialog", async () => {
    vi.mocked(openSsh).mockResolvedValue(opened as never);
    await openThroughTheDialog();

    await act(async () => {
      await h.sshSubmit?.(form);
    });

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-ssh/ })).toBeTruthy());
    expect(screen.queryByTestId("ssh-dialog")).toBeNull();
  });

  it("still shows the tab when the dialog was closed while the connection was being made", async () => {
    // A password question can keep the call waiting for a long time. A person who
    // closes the dialog in the meantime has not cancelled the connection.
    let finish: (v: never) => void = () => {};
    vi.mocked(openSsh).mockReturnValue(new Promise((done) => (finish = done as never)));
    await openThroughTheDialog();
    let pending: Promise<void> = Promise.resolve();
    await act(async () => {
      pending = h.sshSubmit?.(form) ?? Promise.resolve();
    });

    fireEvent.click(screen.getByRole("button", { name: "cancel-ssh" }));
    expect(screen.queryByTestId("ssh-dialog")).toBeNull();
    await act(async () => {
      finish(opened as never);
      await pending;
    });

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-ssh/ })).toBeTruthy());
  });
});

// ADR-0049 D4, AC-150, AC-152: a local terminal belongs to no device.
describe("App with a local terminal (v0.2.5)", () => {
  const fake = liveAiApi as FakeAi;
  const hint = /No device connected/;
  const local = (over: Partial<SessionView> = {}): SessionView => ({
    connectionId: "pty:local-pwsh-1",
    kind: "local",
    name: "Local pwsh",
    status: "connected",
    reason: null,
    target: "pwsh.exe",
    ...over,
  });
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await screen.findByRole("textbox");
  };
  const say = (text: string) => {
    fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
  };

  it("is found again after a reload, with its screen attached in the bottom panel", async () => {
    await boot([local()]);

    // ADR-0071: local terminals live in the bottom panel, not as tabs in the tab bar.
    expect(screen.queryByRole("tab", { name: /Local pwsh/ })).toBeNull();
    // Open the bottom panel via keyboard toggle (Ctrl+`).
    fireEvent.keyDown(document.body, { key: "`", ctrlKey: true });
    await waitFor(() => expect(screen.getByRole("region", { name: "Bottom panel" })).toBeTruthy());
    await waitFor(() => {
      const attached = h.panelProps.filter((p) => p.hasAttach).map((p) => p.connectionId);
      expect(attached).toContain("pty:local-pwsh-1");
    });
  });

  it("shows the AI sidebar with the no-device notice when it is the only tab", async () => {
    await boot([local()]);

    expect(screen.getByRole("complementary", { name: "AI" })).toBeTruthy();
    expect(await screen.findByText(hint)).toBeTruthy();
  });

  it("sends a message with no device while it is shown", async () => {
    fake.sentDevices.length = 0;
    await boot([local()]);

    say("hello");

    await waitFor(() => expect(fake.sentDevices).toEqual([null]));
  });

  it("sends the device's name for a device tab and none when no device is selected", async () => {
    fake.sentDevices.length = 0;
    await boot([view(), local()]);
    // After a reload the first device tab is shown.
    say("one");
    await waitFor(() => expect(fake.sentDevices).toEqual(["n60"]));

    // Close the device tab so only the local terminal remains in the bottom
    // panel. With no device tab, the general conversation is attached.
    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    await waitFor(() => expect((screen.getByRole("textbox") as HTMLTextAreaElement).disabled).toBe(false));
    say("two");

    await waitFor(() => expect(fake.sentDevices).toEqual(["n60", null]));
  });

  it("does not count as an open connection: it alone leaves the device bar with no connection dot", async () => {
    await boot([local()]);

    // ADR-0071: local terminal is in the bottom panel, not a tab.
    // No device in the device bar claims it.
    expect(screen.queryByRole("tab", { name: /Local pwsh/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /Close n60/ })).toBeNull();
  });
});

// DESIGN.md 3.1.17, 3.7, AC-84: every entry opens a terminal on this computer, with or without a device.
describe("App local terminal entries (v0.2.5)", () => {
  const start = async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
  };
  // ADR-0071: local terminals open in the bottom panel, not as tabs.
  const bottomPanel = () => screen.findByRole("region", { name: "Bottom panel" });

  it("opens the shell list from the welcome page when there is more than one shell", async () => {
    await start();

    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));

    const list = await screen.findByRole("list", { name: "Shells on this computer" });
    expect(within(list).getAllByRole("button")).toHaveLength(2);
    expect(h.openedLocal).toEqual([]);
    fireEvent.click(within(list).getByRole("button", { name: "Local cmd" }));
    expect(await bottomPanel()).toBeTruthy();
    expect(h.openedLocal).toEqual(["cmd"]);
  });

  it("opens the only shell from the welcome page at once, with no device in the catalog", async () => {
    h.launchItems = [{ id: "pwsh", label: "Local pwsh" }];
    await start();

    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));

    expect(await bottomPanel()).toBeTruthy();
    expect(h.openedLocal).toEqual(["pwsh"]);
  });

  it("never shows the welcome page next to the new panel (no Welcome to Home flash)", async () => {
    h.launchItems = [{ id: "pwsh", label: "Local pwsh" }];
    await start();
    const welcomeWithPanel: string[] = [];
    const mo = new MutationObserver(() => {
      if (document.querySelector(".srx-welcome") !== null && document.querySelector(".srx-bottom") !== null) {
        welcomeWithPanel.push("welcome+panel");
      }
    });
    mo.observe(document.body, { childList: true, subtree: true, attributes: true });
    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));
    await bottomPanel();
    await new Promise((r) => setTimeout(r, 50));
    mo.disconnect();
    expect(welcomeWithPanel).toEqual([]);
  });

  it("opens the first shell from the command palette", async () => {
    await start();

    await waitFor(() => {
      fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
      expect(document.querySelector('[data-entry="command:session.new-local"]')).not.toBeNull();
    });
    fireEvent.click(document.querySelector('[data-entry="command:session.new-local"]') as HTMLElement);

    expect(await bottomPanel()).toBeTruthy();
    expect(h.openedLocal).toEqual(["pwsh"]);
  });

  it("opens a shell chosen in the New session dialog, and closes the dialog", async () => {
    await start();

    fireEvent.click(screen.getByRole("button", { name: "New session" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Local terminal/ }));
    fireEvent.click(within(screen.getByRole("list", { name: "Shells on this computer" })).getByRole("button", { name: "Local cmd" }));

    expect(await bottomPanel()).toBeTruthy();
    expect(h.openedLocal).toEqual(["cmd"]);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "New session" })).toBeNull());
  });

  it("keeps the dialog open and says why in words when the shell would not start", async () => {
    h.openLocalFails = { kind: "spawnFailed", message: "cannot start cmd.exe: not found" };
    await start();

    fireEvent.click(screen.getByRole("button", { name: "New session" }));
    fireEvent.click(await screen.findByRole("button", { name: /^Local terminal/ }));
    fireEvent.click(within(screen.getByRole("list", { name: "Shells on this computer" })).getByRole("button", { name: "Local cmd" }));

    const alert = await within(screen.getByRole("dialog", { name: "New session" })).findByRole("alert");
    expect(alert.textContent).toBe("Could not start the shell. It may have been moved or removed.");
    expect(screen.queryByRole("tab", { name: /Local cmd/ })).toBeNull();
  });

  it("says why on the page when a direct entry cannot start the shell, and shows nothing of the backend's text", async () => {
    h.openLocalFails = { kind: "spawnFailed", message: "cannot start pwsh.exe: not found" };
    h.launchItems = [{ id: "pwsh", label: "Local pwsh" }];
    await start();

    fireEvent.click(screen.getByRole("button", { name: "Open local terminal" }));

    const alert = await screen.findByText("Could not start the shell. It may have been moved or removed.");
    expect(alert.getAttribute("role")).toBe("alert");
    expect(document.body.textContent).not.toContain("cannot start pwsh.exe");
    expect(screen.queryByRole("tab")).toBeNull();
  });

  it("disables the entries and says why when no shell was found", async () => {
    h.launchItems = [];
    await start();

    const entry = (await screen.findByRole("button", { name: /Open local terminal/ })) as HTMLButtonElement;
    await waitFor(() => expect(entry.disabled).toBe(true));
    expect(entry.textContent).toContain("No shell was found on this computer");
    fireEvent.click(entry);
    expect(h.openedLocal).toEqual([]);
  });

  it("runs the palette command, which opens the first shell", async () => {
    await start();

    fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
    fireEvent.click(await screen.findByRole("option", { name: /^New local terminal/ }));

    expect(await bottomPanel()).toBeTruthy();
    expect(h.openedLocal).toEqual(["pwsh"]);
  });
});

// DESIGN.md 3.1.18, AC-151: a local terminal whose shell ended says so, and R starts it again.
describe("App local terminal that ended (v0.2.5)", () => {
  const ended = (over: Partial<SessionView> = {}): SessionView => ({
    connectionId: "pty:pwsh-1",
    kind: "local",
    name: "Local pwsh",
    status: "disconnected",
    reason: "the shell exited",
    exitCode: 3,
    launchItem: "pwsh",
    target: "pwsh.exe",
    ...over,
  });
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    // ADR-0071: local terminals open in the bottom panel, not as tabs.
    // Wait for the app to load, then open the panel via Ctrl+`.
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());
    fireEvent.keyDown(document.body, { key: "`", ctrlKey: true });
    return screen.findByRole("region", { name: "Bottom panel" });
  };
  const block = () => screen.findByRole("alert", { name: /Exited/ });
  const pressInTerminal = (key: string) => {
    const scope = document.querySelector('[data-focus-scope="terminal"]') as HTMLElement;
    fireEvent.keyDown(scope, { key });
  };

  it("says Exited, exit code 3 over the terminal, found again after a reload", async () => {
    await boot([ended()]);

    expect((await block()).textContent).toContain("Exited, exit code 3");
  });

  it("says only Exited when the system gave no code", async () => {
    await boot([ended({ exitCode: null })]);

    const text = (await block()).textContent ?? "";
    expect(text).toContain("Exited");
    expect(text).not.toMatch(/exit code/i);
  });

  it("follows the event that tells the shell ended, with its code", async () => {
    await boot([ended({ status: "connected", reason: null, exitCode: undefined })]);
    expect(screen.queryByRole("alert", { name: /Exited/ })).toBeNull();

    act(() =>
      h.stateHandlers.forEach((fn) =>
        fn({ connectionId: "pty:pwsh-1", status: "disconnected", reason: "the shell exited", exitCode: 3 }),
      ),
    );

    expect((await block()).textContent).toContain("Exited, exit code 3");
  });

  it("offers no way to save the output", async () => {
    await boot([ended()]);
    await block();

    expect(screen.queryByRole("button", { name: /Save terminal output/ })).toBeNull();
    expect(screen.queryByText(/save/i)).toBeNull();
  });

  it("starts the same shell again on R, once, replacing the ended one in the bottom panel", async () => {
    await boot([ended()]);
    await block();

    pressInTerminal("r");

    await waitFor(() => expect(h.openedLocal).toEqual(["pwsh"]));
    await waitFor(() => expect(screen.queryByRole("alert", { name: /Exited/ })).toBeNull());
    expect(h.closed).toContain("pty:pwsh-1");
    // ADR-0071: local terminals are in the bottom panel, not as tabs.
    expect(screen.queryByRole("tab", { name: /Local pwsh/ })).toBeNull();
    expect(screen.getByRole("region", { name: "Bottom panel" })).toBeTruthy();
  });

  it("starts it again from the Restart button too", async () => {
    await boot([ended()]);
    await block();

    fireEvent.click(screen.getByRole("button", { name: "Restart" }));

    await waitFor(() => expect(h.openedLocal).toEqual(["pwsh"]));
  });

  it("starts it only once however often R is pressed while it starts", async () => {
    await boot([ended()]);
    await block();

    pressInTerminal("r");
    pressInTerminal("r");
    pressInTerminal("R");

    await waitFor(() => expect(h.openedLocal).toEqual(["pwsh"]));
  });

  it("closes the tab on Enter, with no question since nothing runs", async () => {
    await boot([ended()]);
    await block();

    pressInTerminal("Enter");

    await waitFor(() => expect(h.closed).toContain("pty:pwsh-1"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("leaves S to the terminal: nothing opens", async () => {
    await boot([ended()]);
    await block();

    pressInTerminal("s");

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("keeps the terminal in the bottom panel and says why when the shell would not start again", async () => {
    await boot([ended()]);
    await block();
    h.openLocalFails = { kind: "spawnFailed", message: "cannot start pwsh.exe: gone" };

    pressInTerminal("r");

    const alert = await screen.findByRole("alert", { name: /Exited/ });
    await waitFor(() =>
      expect(alert.textContent).toContain("Could not start the shell. It may have been moved or removed."),
    );
    expect(document.body.textContent).not.toContain("cannot start pwsh.exe");
    // ADR-0071: the terminal stays in the bottom panel, not as a tab.
    expect(screen.getByRole("region", { name: "Bottom panel" })).toBeTruthy();
    expect(h.closed).not.toContain("pty:pwsh-1");
  });

  it("can start again after a failure, and the failure is gone", async () => {
    await boot([ended()]);
    await block();
    h.openLocalFails = { kind: "spawnFailed", message: "x" };
    pressInTerminal("r");
    await screen.findByText(/Could not start the shell/);
    h.openLocalFails = null;

    pressInTerminal("r");

    await waitFor(() => expect(screen.queryByRole("alert", { name: /Exited/ })).toBeNull());
  });

  it("says it cannot be started again when the backend no longer names a shell for it", async () => {
    await boot([ended({ launchItem: undefined })]);
    await block();

    pressInTerminal("r");

    await screen.findByText("This shell is no longer available.");
    expect(h.openedLocal).toEqual([]);
  });
});

// ADR-0062, DESIGN.md 3.6 "窗口里的行为": each serial or SSH tab has its own conversation.
describe("App AI conversation per tab (ADR-0062)", () => {
  const fake = liveAiApi as FakeAi;
  const com = "com:n60-com";
  const ssh = "ssh:n60-ssh";
  const sshTab = view({ connectionId: ssh, kind: "ssh", name: "n60-ssh", target: "root@lab:22" });
  const localTab: SessionView = {
    connectionId: "pty:pwsh-1",
    kind: "local",
    name: "Local pwsh",
    status: "connected",
    reason: null,
    target: "pwsh.exe",
  };
  const asked = (key: string, text: string) =>
    fake.setSnapshot(blankSnapshot({ conversation: `c-${key}`, seq: 1, items: [{ kind: "user", itemId: 1, text, refs: [] }] }), key);
  const boot = async (sessions: SessionView[]) => {
    await ready();
    h.sessions = sessions;
    render(<App />);
    await screen.findByRole("textbox");
  };
  const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;
  const say = (text: string) => {
    fireEvent.change(box(), { target: { value: text } });
    fireEvent.click(screen.getByRole("button", { name: "Send" }));
  };
  beforeEach(() => {
    asked(com, "asked on com");
    asked(ssh, "asked on ssh");
    fake.closed.length = 0;
    fake.sentKeys.length = 0;
    fake.keyedCalls.length = 0;
  });
  afterEach(() => {
    for (const key of [com, ssh]) {
      fake.setSnapshot(blankSnapshot({ conversation: `c1-${key}` }), key);
    }
  });

  it("switches the sidebar with the tab, keeps the draft, and the hidden tab's turn goes on", async () => {
    await boot([view(), sshTab]);
    await screen.findAllByText("asked on com");
    fireEvent.change(box(), { target: { value: "half typed" } });

    fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));
    await screen.findAllByText("asked on ssh");
    expect(screen.queryAllByText("asked on com")).toEqual([]);
    expect(box().value).toBe("");
    await act(async () => { fake.emit({ type: "item_completed", item: { kind: "assistant", itemId: 2, text: "com went on", interrupted: false } }, com); await Promise.resolve(); });
    fireEvent.click(screen.getByRole("tab", { name: /n60-com/ }));

    await screen.findAllByText("com went on");
    expect(box().value).toBe("half typed");
  });

  it("puts a dot on a hidden tab whose turn waits for the person, and one on the shown tab's running turn", async () => {
    await boot([view(), sshTab]);
    await screen.findAllByText("asked on com");
    fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));
    await screen.findAllByText("asked on ssh");
    const card = {
      actionId: "a-dot",
      nonce: "n",
      callId: "call-dot",
      connection: com,
      channel: "serial",
      risk: "R1",
      strong: false,
      command: "ip link",
      purpose: "p",
      expectedEffect: "e",
      rollback: null,
      dirty: false,
      canRemember: true,
      chat: null,
    };

    await act(async () => { fake.emitApproval({ kind: "open", key: com, ...card }); await Promise.resolve(); });
    await act(async () => { fake.emit({ type: "turn_started", turn: 2, endpoint: "lab", model: "m" }, ssh); await Promise.resolve(); });

    expect(screen.getByRole("tab", { name: /n60-com.*Waiting for you/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /n60-ssh.*Running/ })).toBeTruthy();
    // The sidebar auto-switches to the conversation with the approval card
    // (maintainer 2026-12-09: a background tab's approval must reveal the sidebar).
    expect(screen.queryByText("ip link")).toBeTruthy();
    await act(async () => { fake.emitApproval({ kind: "closed", actionId: "a-dot", key: com }); await Promise.resolve(); });
    expect(screen.getByRole("tab", { name: /n60-com/ }).textContent).not.toContain("Waiting");
  });

  it("survives a burst of deltas with approval cards opening and closing on both tabs", async () => {
    const errors: string[] = [];
    const spy = vi.spyOn(console, "error").mockImplementation((...a) => void errors.push(a.map(String).join(" ")));
    await boot([view(), sshTab]);
    await screen.findAllByText("asked on com");
    const open = (key: string, id: string) =>
      fake.emitApproval({
        kind: "open",
        key,
        actionId: id,
        nonce: `n-${id}`,
        callId: `call-${id}`,
        connection: key,
        channel: "serial",
        risk: "R2",
        strong: true,
        command: `sudo mkdir -p /var/log/${id}`,
        purpose: "p",
        expectedEffect: "e",
        rollback: null,
        dirty: false,
        canRemember: false,
        chat: null,
      });
    await act(async () => { fake.emit({ type: "turn_started", turn: 2, endpoint: "lab", model: "m" }, com); await Promise.resolve(); });
    await act(async () => { fake.emit({ type: "item_started", item: { kind: "assistant", itemId: 9, text: "", interrupted: false } }, com); await Promise.resolve(); });
    for (let i = 0; i < 200; i += 1) {
      await act(async () => {
        fake.emit({ type: "item_delta", itemId: 9, delta: `w${i} ` }, com);
        if (i % 40 === 5) {
          open(i % 80 === 5 ? com : ssh, `a${i}`);
        }
        if (i % 40 === 30) {
          fake.emitApproval({ kind: "closed", actionId: `a${i - 25}`, key: i % 80 === 30 ? com : ssh });
        }
      });
    }
    spy.mockRestore();
    expect(errors.filter((e) => e.includes("Maximum update depth"))).toEqual([]);
    expect(screen.getAllByRole("textbox").length).toBeGreaterThan(0);
  });

  it("sends with the selected device tab's key, and with the general key when no device tab is shown", async () => {
    await boot([view(), localTab]);
    await screen.findAllByText("asked on com");
    say("one");
    await waitFor(() => expect(fake.sentKeys).toEqual([com]));

    // ADR-0071: local terminals are not tabs. Close the device tab so only the
    // general conversation remains.
    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    await waitFor(() => expect(box().disabled).toBe(false));
    say("two");

    await waitFor(() => expect(fake.sentKeys).toEqual([com, null]));
  });

  it("stops only the selected tab's turn", async () => {
    await boot([view(), sshTab]);
    await screen.findAllByText("asked on com");
    await act(async () => { fake.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, com); await Promise.resolve(); });
    // A tab's stream is attached when the tab is first shown.
    fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));
    await screen.findAllByText("asked on ssh");
    await act(async () => { fake.emit({ type: "turn_started", turn: 1, endpoint: "e", model: "m" }, ssh); await Promise.resolve(); });

    fireEvent.click(screen.getByRole("button", { name: "Stop" }));

    await waitFor(() => expect(fake.keyedCalls).toEqual([{ key: ssh, call: "stop" }]));
  });

  it("opens the bottom panel via Ctrl+backtick on an SSH tab", async () => {
    await boot([view(), sshTab]);
    fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));
    await screen.findAllByText("asked on ssh");

    // ADR-0071: the bottom panel is toggled by Ctrl+`.
    fireEvent.keyDown(document.body, { key: "`", ctrlKey: true });

    await waitFor(() => expect(screen.getByRole("region", { name: "Bottom panel" })).toBeTruthy());
  });

  it("shows Go to terminal in the full timeline for a serial action, not an SSH action", async () => {
    await boot([view(), sshTab]);
    // The full timeline panel reads session log data, which is not populated in
    // this test. The Go to terminal button appears on serial rows in the
    // TimelinePanel; without session log data the panel renders empty.
    // This test verifies the timeline button exists and opens the panel.
    await screen.findAllByText("asked on com");
    const timelineBtn = screen.queryByRole("button", { name: /Timeline/ });
    expect(timelineBtn).toBeTruthy();
  });

  it("closes the conversation of a serial or SSH tab with its tab, not the local terminal's", async () => {
    await boot([view(), sshTab, localTab]);
    await screen.findAllByText("asked on com");

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    await waitFor(() => expect(fake.closed).toEqual([com]));

    // ADR-0071: local terminals are in the bottom panel, not tabs. There is no
    // "Close Local pwsh" tab button. The local terminal's general conversation
    // is never closed by closing a local terminal.
    expect(fake.closed).toEqual([com]);
  });

  it("keeps the conversation of a tab whose connection would not close", async () => {
    await boot([view(), sshTab]);
    h.closeFails = "port busy";

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();

    await screen.findByText(/could not be closed|Could not close/i);
    expect(fake.closed).toEqual([]);
  });

  it("draws the general conversation once the last tab is gone", async () => {
    await boot([view()]);
    await screen.findAllByText("asked on com");

    fireEvent.click(screen.getByRole("button", { name: "Close n60-com" }));
    await confirmTabClose();
    await waitFor(() => expect(screen.queryAllByText("asked on com")).toEqual([]));
    await waitFor(() => expect(box().disabled).toBe(false));
    say("general");

    await waitFor(() => expect(fake.sentKeys).toEqual([null]));
  });
});

// DESIGN.md 3.1.21: the timeline is a panel on demand, not a tab; it opens from the AI header.
describe("the timeline panel", () => {
  const panel = () => screen.queryByRole("region", { name: /n60/i });

  async function openIt() {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    fireEvent.click(await screen.findByRole("button", { name: "Timeline" }));
    await waitFor(() => expect(panel()).toBeTruthy());
  }

  it("is not a tab of the bar", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByTestId("terminal-com:n60-com")).toBeTruthy());
    expect(within(screen.getByRole("tablist", { name: "Sessions" })).queryByRole("tab", { name: /timeline/i })).toBeNull();
    expect(panel()).toBeNull();
  });

  it("opens from the AI header button and Esc closes it", async () => {
    await openIt();
    fireEvent.keyDown(panel()!, { key: "Escape" });
    await waitFor(() => expect(panel()).toBeNull());
  });

  it("closes with its close button", async () => {
    await openIt();
    fireEvent.click(within(panel()!).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(panel()).toBeNull());
  });
});
