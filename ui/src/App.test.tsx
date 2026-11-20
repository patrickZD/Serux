import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { App } from "./App";
import { initI18n } from "./i18n";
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
    answered: [] as unknown[],
    panelProps: [] as Array<{
      connectionId: string;
      banner?: string;
      hasAttach: boolean;
      scrollbackLines?: number;
      fontSize?: number;
    }>,
    serialSubmit: null as null | ((form: unknown) => Promise<void>),
    sshSubmit: null as null | ((form: unknown) => Promise<void>),
    catalogDevices: [{ id: "n60", name: "N60", modelNo: null, softwareVersion: null, tags: [] }],
    openSerialResult: null as unknown,
    openSerialFails: null as unknown,
    attached: [] as string[],
    windowCalls: [] as string[],
    settingsState: null as unknown,
    settingsWrites: [] as unknown[],
    settingsFails: null as string | null,
    settingsHold: null as Promise<void> | null,
    settingsRelease: () => {},
  };
  return state;
});

vi.mock("./settings/api", async (orig) => {
  const real = await orig<typeof import("./settings/api")>();
  return {
    ...real,
    // By default nothing is chosen yet, as on a first run.
    getSettings: async () => {
      if (h.settingsHold !== null) {
        await h.settingsHold;
      }
      return h.settingsState ?? { settings: real.DEFAULT_SETTINGS, problem: null, sessionsPath: "/h/sessions" };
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
    startDragging: async () => void h.windowCalls.push("startDragging"),
    startResizeDragging: async () => {},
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
    listPorts: async () => [],
  };
});
vi.mock("./device/api", async (orig) => {
  const real = await orig<typeof import("./device/api")>();
  return {
    ...real,
    getCatalog: async () => ({
      devices: h.catalogDevices,
      tags: [],
      modelSuggestions: [],
      softwareVersionSuggestions: [],
    }),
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
    }) => {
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
      return <div data-testid={`terminal-${props.connectionId}`} />;
    },
  };
});
vi.mock("./device/DevicePanel", () => ({
  DevicePanel: () => <div data-testid="device-panel" />,
}));
vi.mock("./serial/NewSerialDialog", () => ({
  NewSerialDialog: (props: {
    onSubmit: (f: unknown) => Promise<void>;
    onCancel: () => void;
    onDisconnect?: (d: string, n: string) => Promise<void>;
  }) => {
    h.serialSubmit = props.onSubmit;
    return (
      <div data-testid="serial-dialog">
        <button type="button" onClick={props.onCancel}>
          cancel-serial
        </button>
      </div>
    );
  },
}));
vi.mock("./ssh/NewSshDialog", () => ({
  NewSshDialog: (props: { onSubmit: (f: unknown) => Promise<void>; onCancel: () => void }) => {
    h.sshSubmit = props.onSubmit;
    return (
      <div data-testid="ssh-dialog">
        <button type="button" onClick={props.onCancel}>
          cancel-ssh
        </button>
      </div>
    );
  },
}));
vi.mock("./shell/RecoveryNotice", () => ({ RecoveryNotice: () => null }));

const view = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  ...over,
});

async function ready() {
  localStorage.setItem("serux.language", "en");
  localStorage.setItem("serux.theme", "dark");
  await initI18n({ navigatorLanguages: ["en-US"] });
}

beforeEach(() => {
  localStorage.clear();
  h.sessions = [];
  h.listFails = null;
  h.closeFails = null;
  h.closed = [];
  h.stateHandlers = [];
  h.promptHandlers = [];
  h.shown = [];
  h.answered = [];
  h.panelProps = [];
  h.attached = [];
  h.windowCalls = [];
  h.settingsState = null;
  h.settingsWrites = [];
  h.settingsFails = null;
  h.settingsHold = null;
  h.settingsRelease = () => {};
  h.openSerialResult = null;
  h.openSerialFails = null;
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

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("no backend"));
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
    expect(screen.getByLabelText("Connected")).toBeTruthy();
    expect(screen.getByLabelText("Disconnected")).toBeTruthy();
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

  it("shows the reconnect strip on an SSH tab that has dropped, with the reason", async () => {
    await ready();
    h.sessions = [
      view({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", status: "disconnected", reason: "the connection was closed" }),
    ];

    render(<App />);

    await waitFor(() => expect(screen.getByText("Connection lost")).toBeTruthy());
    expect(screen.getByText("Reason: the connection was closed")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Reconnect" })).toBeTruthy();
  });

  it("does not offer reconnect on a serial tab: the port comes back by itself", async () => {
    await ready();
    h.sessions = [view({ status: "reconnecting", reason: "the port was unplugged" })];

    render(<App />);

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Reconnect" })).toBeNull();
  });

  it("does not offer reconnect on a serial tab even when it is plainly disconnected", async () => {
    // The strip belongs to SSH, which never reconnects by itself. A serial port
    // that is disconnected was closed on purpose or has no fingerprint, and a
    // Reconnect button there would call a command that only knows SSH.
    await ready();
    h.sessions = [view({ status: "disconnected", reason: null })];

    render(<App />);

    await waitFor(() => expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy());
    expect(screen.queryByText("Connection lost")).toBeNull();
    expect(screen.queryByRole("button", { name: "Reconnect" })).toBeNull();
  });

  it("follows a status change that arrives as an event", async () => {
    await ready();
    h.sessions = [view()];
    render(<App />);
    await waitFor(() => expect(screen.getByLabelText("Connected")).toBeTruthy());

    act(() =>
      h.stateHandlers.forEach((fn) =>
        fn({ connectionId: "com:n60-com", status: "reconnecting", reason: "the port was unplugged" }),
      ),
    );

    expect(screen.getByLabelText("Reconnecting")).toBeTruthy();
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
    const banner = h.panelProps.find((p) => p.banner !== undefined)?.banner ?? "";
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
    h.openSerialFails = { kind: "deviceBusy", message: "busy", blockedBy: "n60-com" };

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

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("the session could not be recorded"));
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

  it("keeps the open terminals mounted underneath, so their sessions are not restarted", async () => {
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

  it("opens each new-session dialog from the Session menu", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");
    fireEvent.click(screen.getByRole("menuitem", { name: "New SSH session…" }));
    await waitFor(() => expect(screen.getByTestId("ssh-dialog")).toBeTruthy());
  });

  it("opens the serial dialog for New session, and the device list from the Device menu", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");
    fireEvent.click(screen.getByRole("menuitem", { name: "New session…" }));
    await waitFor(() => expect(screen.getByTestId("serial-dialog")).toBeTruthy());

    menu("Device");
    fireEvent.click(screen.getByRole("menuitem", { name: "Device manager…" }));
    expect(screen.getByTestId("device-panel")).toBeTruthy();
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

    await waitFor(() => expect(h.closed).toEqual(["com:n60-com"]));
  });

  it("keeps Close tab and the unbuilt items disabled when no session is open", async () => {
    await ready();
    render(<App />);
    await waitFor(() => expect(screen.getByRole("button", { name: "New SSH session" })).toBeTruthy());

    menu("Session");

    for (const name of ["Close tab", "Next tab", "Send Break"]) {
      expect(screen.getByRole("menuitem", { name }).getAttribute("aria-disabled")).toBe("true");
    }
    menu("Tools");
    expect(screen.getByRole("menuitem", { name: "Command palette" }).getAttribute("aria-disabled")).toBe("true");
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
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));

    expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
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
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));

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
    fireEvent.click(screen.getByRole("menuitem", { name: "Settings…" }));

    fireEvent.change(screen.getByLabelText("Theme"), { target: { value: "light" } });

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("could not read or save"));
    expect((screen.getByLabelText("Theme") as HTMLSelectElement).value).toBe("dark");
  });

  it("gives the open terminals the saved scrollback and font size", async () => {
    await ready();
    h.sessions = [view()];
    h.settingsState = {
      settings: { language: "en", theme: "dark", fontSize: 16, retention: "never", scrollbackLines: 4000 },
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
      settings: { language: "en", theme: "dark", fontSize: 13, retention: "never", scrollbackLines: 10000 },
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
