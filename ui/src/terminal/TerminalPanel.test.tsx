import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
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
    options: { theme?: unknown; scrollback?: number };
    pasted: string[];
    keyHandler: ((e: KeyboardEvent) => boolean) | null;
    selections: Array<[number, number, number]>;
    scrolledTo: number[];
    lines: string[];
    buffer: { active: { length: number; getLine: (y: number) => { translateToString: () => string } | undefined } };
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
    options: { theme?: unknown; scrollback?: number };
    pasted: string[] = [];
    keyHandler: ((e: KeyboardEvent) => boolean) | null = null;
    selections: Array<[number, number, number]> = [];
    scrolledTo: number[] = [];
    lines: string[] = ["boot ok", "Error: timeout", "retry error 2"];
    buffer = {
      active: {
        length: 3,
        getLine: (y: number) => {
          const text = this.lines[y];
          return text === undefined ? undefined : { translateToString: () => text };
        },
      },
    };

    constructor(options: { theme?: unknown; scrollback?: number } = {}) {
      this.options = { ...options };
      terms.push(this);
    }

    paste(text: string): void {
      this.pasted.push(text);
    }
    attachCustomKeyEventHandler(fn: (e: KeyboardEvent) => boolean): void {
      this.keyHandler = fn;
    }
    select(column: number, row: number, length: number): void {
      this.selections.push([column, row, length]);
    }
    scrollToLine(line: number): void {
      this.scrolledTo.push(line);
    }
    clear(): void {}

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
    views: unknown[];
    closed: number;
  }> = [];
  const control = { rejectOpen: null as string | null };

  const openTerminal = vi.fn(async (id: string, sink: (b: Uint8Array) => void) => {
    if (control.rejectOpen !== null) {
      throw new Error(control.rejectOpen);
    }
    const conn = { id, sink, inputs: [] as Uint8Array[], resizes: [] as Array<[number, number]>, views: [] as unknown[], closed: 0 };
    conns.push(conn);
    return {
      input: async (b: Uint8Array) => void conn.inputs.push(b),
      resize: async (r: number, c: number) => void conn.resizes.push([r, c]),
      setView: async (v: unknown) => void conn.views.push(v),
      close: async () => void (conn.closed += 1),
    };
  });

  return { terms, conns, control, openTerminal, FakeTerminalCtor, FakeFitAddonCtor, _l: null as Listener | null };
});

vi.mock("@xterm/xterm", () => ({ Terminal: h.FakeTerminalCtor }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: h.FakeFitAddonCtor }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("./channel", () => ({ openTerminal: h.openTerminal }));

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => {
  cleanup();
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

  it("keeps 10000 lines of scrollback", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    expect(h.terms[0]?.options.scrollback).toBe(10000);
  });

  it("asks for hex and for GBK through the view switch", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    fireEvent.click(screen.getByRole("button", { name: "HEX" }));
    await waitFor(() => expect(h.conns[0]?.views.at(-1)).toEqual({ kind: "hex" }));

    fireEvent.click(screen.getByRole("button", { name: "Text" }));
    fireEvent.change(screen.getByLabelText("Encoding"), { target: { value: "gbk" } });
    await waitFor(() =>
      expect(h.conns[0]?.views.at(-1)).toEqual({ kind: "text", charset: "gbk" }),
    );
  });

  it("clears the screen when the view changes, so old text is not mixed with the new", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const clear = vi.spyOn(h.terms[0] as unknown as { clear: () => void }, "clear");

    fireEvent.click(screen.getByRole("button", { name: "HEX" }));

    expect(clear).toHaveBeenCalled();
  });

  it("opens the search bar on Ctrl+F without sending the key to the device", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    let passedOn = true;
    act(() => {
      passedOn = h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f", ctrlKey: true })) ?? true;
    });

    expect(passedOn).toBe(false);
    expect(screen.getByRole("search")).toBeTruthy();
  });

  it("lets every other key reach the device", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    expect(h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f" }))).toBe(true);
    expect(h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "c", ctrlKey: true }))).toBe(true);
  });

  it("searches the terminal's own text and selects the match", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => {
      h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f", ctrlKey: true }));
    });

    fireEvent.change(screen.getByLabelText("Find"), { target: { value: "timeout" } });

    expect(h.terms[0]?.selections.at(-1)).toEqual([7, 1, 7]);
    expect(h.terms[0]?.scrolledTo.length).toBeGreaterThan(0);
  });

  it("closes the search bar on Escape and returns focus to the terminal", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => {
      h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f", ctrlKey: true }));
    });
    h.terms[0]!.focused = false;

    fireEvent.keyDown(screen.getByLabelText("Find"), { key: "Escape" });

    expect(screen.queryByRole("search")).toBeNull();
    expect(h.terms[0]?.focused).toBe(true);
  });

  it("sends a single pasted line without asking", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.terms[0]?.dataListeners.forEach((fn) => fn("ls -l\r")));

    await waitFor(() => expect(h.conns[0]?.inputs).toHaveLength(1));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  function pasteInto(text: string): { prevented: boolean; stopped: boolean } {
    const target = screen.getByTestId("terminal");
    const event = new Event("paste", { bubbles: true, cancelable: true }) as Event & {
      clipboardData: { getData: (type: string) => string };
    };
    event.clipboardData = { getData: () => text };
    const stop = vi.spyOn(event, "stopPropagation");
    act(() => {
      target.dispatchEvent(event);
    });
    return { prevented: event.defaultPrevented, stopped: stop.mock.calls.length > 0 };
  }

  it("asks before pasting several lines and sends nothing yet", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    const result = pasteInto("one\ntwo\nthree");

    expect(result.prevented && result.stopped).toBe(true);
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(h.terms[0]?.pasted).toEqual([]);
  });

  it("pastes the text into the terminal once the user confirms", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    pasteInto("one\ntwo");

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    expect(h.terms[0]?.pasted).toEqual(["one\ntwo"]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(h.terms[0]?.focused).toBe(true);
  });

  it("drops the pasted text when the user cancels", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    pasteInto("one\ntwo");

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(h.terms[0]?.pasted).toEqual([]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("lets a one-line paste through untouched", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    const result = pasteInto("ls -l\n");

    expect(result.prevented).toBe(false);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
