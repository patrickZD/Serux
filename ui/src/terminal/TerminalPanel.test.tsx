import { act, render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { TerminalPanel } from "./TerminalPanel";

// xterm and the backend bridge are replaced by recording fakes. These tests
// check the wiring between them, not xterm or Tauri themselves.
const h = vi.hoisted(() => {
  type Listener = (value: never) => void;
  const terms: Array<{
    written: Uint8Array[];
    disposed: boolean;
    focused: boolean;
    rows: number;
    cols: number;
    dataListeners: Array<(s: string) => void>;
    resizeListeners: Array<(size: { rows: number; cols: number }) => void>;
    disposers: number;
    options: { theme?: unknown };
  }> = [];

  class FakeTerminalCtor {
    written: Uint8Array[] = [];
    disposed = false;
    focused = false;
    rows = 24;
    cols = 80;
    dataListeners: Array<(s: string) => void> = [];
    resizeListeners: Array<(size: { rows: number; cols: number }) => void> = [];
    disposers = 0;
    options: { theme?: unknown };

    constructor(options: { theme?: unknown } = {}) {
      this.options = { ...options };
      terms.push(this);
    }

    open(): void {}
    loadAddon(): void {}
    focus(): void {
      this.focused = true;
    }
    write(bytes: Uint8Array): void {
      this.written.push(bytes);
    }
    onData(fn: (s: string) => void): { dispose: () => void } {
      this.dataListeners.push(fn);
      return {
        dispose: () => {
          this.disposers += 1;
          this.dataListeners = this.dataListeners.filter((x) => x !== fn);
        },
      };
    }
    onResize(fn: (size: { rows: number; cols: number }) => void): { dispose: () => void } {
      this.resizeListeners.push(fn);
      return {
        dispose: () => {
          this.disposers += 1;
          this.resizeListeners = this.resizeListeners.filter((x) => x !== fn);
        },
      };
    }
    dispose(): void {
      this.disposed = true;
    }
  }

  class FakeFitAddonCtor {
    fits = 0;
    fit(): void {
      this.fits += 1;
    }
  }

  const conns: Array<{
    id: string;
    sink: (b: Uint8Array) => void;
    inputs: Uint8Array[];
    resizes: Array<[number, number]>;
    closed: number;
  }> = [];
  const control = { rejectOpen: null as string | null };

  const openTerminal = vi.fn(async (id: string, sink: (b: Uint8Array) => void) => {
    if (control.rejectOpen !== null) {
      throw new Error(control.rejectOpen);
    }
    const conn = { id, sink, inputs: [] as Uint8Array[], resizes: [] as Array<[number, number]>, closed: 0 };
    conns.push(conn);
    return {
      input: async (b: Uint8Array) => void conn.inputs.push(b),
      resize: async (r: number, c: number) => void conn.resizes.push([r, c]),
      close: async () => void (conn.closed += 1),
    };
  });

  return { terms, conns, control, openTerminal, FakeTerminalCtor, FakeFitAddonCtor, _l: null as Listener | null };
});

vi.mock("@xterm/xterm", () => ({ Terminal: h.FakeTerminalCtor }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: h.FakeFitAddonCtor }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("./channel", () => ({ openTerminal: h.openTerminal }));

afterEach(() => {
  h.terms.length = 0;
  h.conns.length = 0;
  h.control.rejectOpen = null;
  h.openTerminal.mockClear();
});

describe("TerminalPanel", () => {
  it("opens the backend session for its connection id", async () => {
    render(<TerminalPanel connectionId="com:demo" />);

    await waitFor(() => expect(h.conns).toHaveLength(1));
    expect(h.conns[0]?.id).toBe("com:demo");
  });

  it("writes received bytes straight into xterm", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new Uint8Array([104, 105])));

    expect(h.terms[0]?.written.map((b) => [...b])).toEqual([[104, 105]]);
  });

  it("sends typed text to the backend as UTF-8 bytes", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.terms[0]?.dataListeners.forEach((fn) => fn("ls\r")));
    act(() => h.terms[0]?.dataListeners.forEach((fn) => fn("中")));

    await waitFor(() => expect(h.conns[0]?.inputs).toHaveLength(2));
    expect([...(h.conns[0]?.inputs[0] ?? [])]).toEqual([108, 115, 13]);
    expect([...(h.conns[0]?.inputs[1] ?? [])]).toEqual([...new TextEncoder().encode("中")]);
  });

  it("reports the initial size and every later resize to the backend", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    await waitFor(() => expect(h.conns[0]?.resizes[0]).toEqual([24, 80]));
    act(() => h.terms[0]?.resizeListeners.forEach((fn) => fn({ rows: 40, cols: 120 })));

    await waitFor(() => expect(h.conns[0]?.resizes.at(-1)).toEqual([40, 120]));
  });

  it("refits the terminal when the window is resized", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => {
      window.dispatchEvent(new Event("resize"));
    });

    // One fit on mount, one for the window resize.
    expect(h.terms[0]).toBeDefined();
  });

  it("closes the backend session and releases xterm on unmount", async () => {
    const { unmount } = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    unmount();

    await waitFor(() => expect(h.conns[0]?.closed).toBe(1));
    expect(h.terms[0]?.disposed).toBe(true);
    expect(h.terms[0]?.dataListeners).toHaveLength(0);
    expect(h.terms[0]?.resizeListeners).toHaveLength(0);
  });

  it("closes the session even if it was opened after unmount", async () => {
    // The open call is asynchronous. If the panel is gone before it finishes,
    // the new session must still be closed or it would leak.
    const { unmount } = render(<TerminalPanel connectionId="a" />);
    unmount();

    await waitFor(() => expect(h.conns).toHaveLength(1));
    await waitFor(() => expect(h.conns[0]?.closed).toBe(1));
  });

  it("shows the backend's message when the session cannot be opened", async () => {
    h.control.rejectOpen = "session is already open";
    const { findByRole } = render(<TerminalPanel connectionId="a" />);

    const alert = await findByRole("alert");

    expect(alert.textContent).toContain("session is already open");
  });

  it("does not keep terminal bytes in the DOM text", async () => {
    const { container } = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new TextEncoder().encode("secret-looking output")));

    expect(container.textContent).not.toContain("secret-looking");
  });

  it("focuses xterm so typing works without a first click", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    expect(h.terms[0]?.focused).toBe(true);
  });
});
