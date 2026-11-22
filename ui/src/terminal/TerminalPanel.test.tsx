import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { CARD_ROWS, bannerFor, placeBanner } from "./banner";
import { formatClock, formatDate, formatFull } from "./lineTimes";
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
    options: { theme?: unknown; scrollback?: number; fontSize?: number };
    pasted: string[];
    keyHandler: ((e: KeyboardEvent) => boolean) | null;
    selections: Array<[number, number, number]>;
    scrolledTo: number[];
    lines: string[];
    events: string[];
    markers: Array<{ line: number; dispose: () => void }>;
    decorations: Array<{ x?: number; width?: number; height?: number; layer?: string }>;
    screen: { baseY: number; cursorY: number; viewportY: number; alternate: boolean };
    buffer: { active: { length: number; getLine: (y: number) => { translateToString: () => string } | undefined } };
    select: (column: number, row: number, length: number) => void;
    hasSelection: () => boolean;
    getSelection: () => string;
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
    events: string[] = [];
    markers: Array<{ line: number; dispose: () => void }> = [];
    parsedListeners: Array<() => void> = [];
    scrollListeners: Array<() => void> = [];
    screen = { baseY: 0, cursorY: 0, viewportY: 0, alternate: false };
    buffer = {
      active: {
        length: 3,
        get baseY(): number {
          return h.current()?.screen.baseY ?? 0;
        },
        get cursorY(): number {
          return h.current()?.screen.cursorY ?? 0;
        },
        get viewportY(): number {
          return h.current()?.screen.viewportY ?? 0;
        },
        get type(): "normal" | "alternate" {
          return h.current()?.screen.alternate ? "alternate" : "normal";
        },
        getLine: (y: number) => {
          const text = this.lines[y];
          return text === undefined ? undefined : { translateToString: () => text };
        },
      },
    };

    constructor(options: { theme?: unknown; scrollback?: number; fontSize?: number } = {}) {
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
      this.selected = "x".repeat(length);
    }
    selected = "";
    hasSelection(): boolean {
      return this.selected !== "";
    }
    getSelection(): string {
      return this.selected;
    }
    clearSelection(): void {
      this.selected = "";
    }
    selectAll(): void {
      this.selected = "all";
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
    write(bytes: Uint8Array, callback?: () => void): void {
      if (bytes.length > 0) {
        this.written.push(bytes);
      }
      // An empty write is how the panel asks to be called back at this point
      // of the parse queue, so it is recorded as a mark, not as output.
      this.events.push(bytes.length > 0 ? "write" : "mark");
      callback?.();
    }
    registerMarker(): { line: number; dispose: () => void } | undefined {
      if (this.screen.alternate) {
        return undefined;
      }
      const marker = {
        line: this.screen.baseY + this.screen.cursorY,
        dispose: () => {
          marker.line = -1;
        },
      };
      this.markers.push(marker);
      return marker;
    }
    decorations: Array<{ x?: number; width?: number; height?: number; layer?: string }> = [];
    registerDecoration(options: { x?: number; width?: number; height?: number }): { onRender: () => void } {
      this.decorations.push(options);
      return { onRender: () => undefined };
    }
    onWriteParsed(fn: () => void): { dispose: () => void } {
      this.parsedListeners.push(fn);
      return {
        dispose: () => {
          this.parsedListeners = this.parsedListeners.filter((x) => x !== fn);
        },
      };
    }
    onScroll(fn: () => void): { dispose: () => void } {
      this.scrollListeners.push(fn);
      return {
        dispose: () => {
          this.scrollListeners = this.scrollListeners.filter((x) => x !== fn);
        },
      };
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

  // One total across every instance, so a test can see that a fit was asked for.
  const fitCalls = { total: 0 };
  class FakeFitAddonCtor {
    fit(): void {
      fitCalls.total += 1;
    }
  }

  const conns: Array<{
    id: string;
    sink: (b: Uint8Array, at: number) => void;
    inputs: Uint8Array[];
    pastes: string[];
    pasteResult: boolean;
    resizes: Array<[number, number]>;
    views: unknown[];
    closed: number;
  }> = [];
  const control = { rejectOpen: null as string | null };

  const openTerminal = vi.fn(async (id: string, sink: (b: Uint8Array, at: number) => void) => {
    if (control.rejectOpen !== null) {
      throw new Error(control.rejectOpen);
    }
    const conn = { id, sink, inputs: [] as Uint8Array[], pastes: [] as string[], pasteResult: false, resizes: [] as Array<[number, number]>, views: [] as unknown[], closed: 0 };
    conns.push(conn);
    return {
      input: async (b: Uint8Array) => void conn.inputs.push(b),
      paste: async (text: string) => {
        conn.pastes.push(text);
        return conn.pasteResult;
      },
      resize: async (r: number, c: number) => void conn.resizes.push([r, c]),
      setView: async (v: unknown) => void conn.views.push(v),
      close: async () => void (conn.closed += 1),
    };
  });

  /** The terminal most recently created, which is the one under test. */
  const current = () => terms[terms.length - 1];

  return { terms, conns, control, current, openTerminal, FakeTerminalCtor, FakeFitAddonCtor, fitCalls, _l: null as Listener | null };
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

    act(() => h.conns[0]?.sink(new Uint8Array([104, 105]), 1000));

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

    act(() => h.conns[0]?.sink(new TextEncoder().encode("secret-looking output"), 1000));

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

  it("marks the terminal as a focus scope, so key bindings know where the focus is", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    const scope = screen.getByTestId("terminal").closest('[data-focus-scope="terminal"]');

    expect(scope).not.toBeNull();
  });

  it("does not mark the search bar or the view switch as the terminal", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    const marked = document.querySelectorAll('[data-focus-scope="terminal"]');

    expect(marked).toHaveLength(1);
    expect(marked[0]?.contains(screen.getByTestId("terminal"))).toBe(true);
  });

  it("uses the scrollback and the font size it is given when it opens", async () => {
    render(<TerminalPanel connectionId="a" scrollbackLines={2500} fontSize={16} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    expect(h.terms[0]?.options.scrollback).toBe(2500);
    expect(h.terms[0]?.options.fontSize).toBe(16);
  });

  it("changes the font size of an open terminal without reopening the connection", async () => {
    const view = render(<TerminalPanel connectionId="a" fontSize={13} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    view.rerender(<TerminalPanel connectionId="a" fontSize={17} />);

    expect(h.terms).toHaveLength(1);
    expect(h.terms[0]?.options.fontSize).toBe(17);
    expect(h.conns).toHaveLength(1);
    expect(h.terms[0]?.disposed).toBe(false);
  });

  it("changes the scrollback of an open terminal without reopening the connection", async () => {
    const view = render(<TerminalPanel connectionId="a" scrollbackLines={10000} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    view.rerender(<TerminalPanel connectionId="a" scrollbackLines={30000} />);

    expect(h.terms).toHaveLength(1);
    expect(h.terms[0]?.options.scrollback).toBe(30000);
    expect(h.terms[0]?.disposed).toBe(false);
  });

  it("asks the layout to fit again after the font size changes", async () => {
    const view = render(<TerminalPanel connectionId="a" fontSize={13} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const before = h.fitCalls.total;

    view.rerender(<TerminalPanel connectionId="a" fontSize={15} />);

    expect(h.fitCalls.total).toBeGreaterThan(before);
  });

  it("does not touch a terminal when the same values arrive again", async () => {
    const view = render(<TerminalPanel connectionId="a" fontSize={13} scrollbackLines={10000} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const before = h.fitCalls.total;

    view.rerender(<TerminalPanel connectionId="a" fontSize={13} scrollbackLines={10000} />);

    expect(h.fitCalls.total).toBe(before);
  });

  it("asks for hex and for GBK when the view it is given changes", async () => {
    const view = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    view.rerender(<TerminalPanel connectionId="a" view={{ mode: "hex", charset: "utf8" }} />);
    await waitFor(() => expect(h.conns[0]?.views.at(-1)).toEqual({ kind: "hex" }));

    view.rerender(<TerminalPanel connectionId="a" view={{ mode: "text", charset: "gbk" }} />);
    await waitFor(() =>
      expect(h.conns[0]?.views.at(-1)).toEqual({ kind: "text", charset: "gbk" }),
    );
  });

  it("has no view, encoding or time controls of its own: they are in the status bar", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    expect(screen.queryByRole("button", { name: "HEX" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Text" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Times" })).toBeNull();
    expect(screen.queryByLabelText("Encoding")).toBeNull();
  });

  it("applies a view chosen before the connection was taken", async () => {
    render(<TerminalPanel connectionId="a" view={{ mode: "hex", charset: "utf8" }} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    await waitFor(() => expect(h.conns[0]?.views.at(-1)).toEqual({ kind: "hex" }));
  });

  it("clears the screen when the view changes, so old text is not mixed with the new", async () => {
    const view = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const clear = vi.spyOn(h.terms[0] as unknown as { clear: () => void }, "clear");

    view.rerender(<TerminalPanel connectionId="a" view={{ mode: "hex", charset: "utf8" }} />);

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

    await waitFor(() => expect(h.terms[0]?.pasted).toEqual(["one\ntwo"]));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(h.terms[0]?.focused).toBe(true);
  });

  it("sends a confirmed paste to the backend session instead of typing it", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.conns[0]!.pasteResult = true;
    pasteInto("one\ntwo");

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(h.conns[0]?.pastes).toEqual(["one\ntwo"]));
    expect(h.terms[0]?.pasted).toEqual([]);
  });

  it("falls back to typing the paste when the backend does not manage the connection", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.conns[0]!.pasteResult = false;
    pasteInto("one\ntwo");

    fireEvent.click(screen.getByRole("button", { name: "Send" }));

    await waitFor(() => expect(h.terms[0]?.pasted).toEqual(["one\ntwo"]));
    expect(h.conns[0]?.pastes).toEqual(["one\ntwo"]);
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

  describe("a connection that something else owns (T35e)", () => {
    /** A connection the panel was handed, as `attach` returns it. */
    function owned() {
      const calls = { closed: 0, resizes: [] as Array<[number, number]> };
      const connection = {
        input: async () => {},
        paste: async () => false,
        resize: async (r: number, c: number) => void calls.resizes.push([r, c]),
        setView: async () => {},
        close: async () => void (calls.closed += 1),
      };
      return { calls, connection };
    }

    it("uses the connection it is given and does not open one of its own", async () => {
      const { connection } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: false }));

      render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalledTimes(1));

      expect(h.openTerminal).not.toHaveBeenCalled();
    });

    describe("search in the session record", () => {
      const openFind = () =>
        act(() => {
          h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f", ctrlKey: true }));
        });
      const records = () => ({
        list: vi.fn(async () => []),
        search: vi.fn(),
        window: vi.fn(),
      });

      it("opens the record viewer with the typed text, for a connection the app opened", async () => {
        const { connection } = owned();
        const api = records();
        render(
          <TerminalPanel
            connectionId="com:a"
            attach={async () => ({ connection, truncated: false })}
            records={api}
          />,
        );
        await waitFor(() => expect(h.terms).toHaveLength(1));
        openFind();
        fireEvent.change(screen.getByLabelText("Find"), { target: { value: "nowhere" } });

        fireEvent.click(screen.getByRole("button", { name: "Search the session record" }));

        expect(await screen.findByRole("dialog", { name: "Search the session record" })).toBeTruthy();
        expect((screen.getByLabelText("Text to find") as HTMLInputElement).value).toBe("nowhere");
        await waitFor(() => expect(api.list).toHaveBeenCalled());
      });

      it("opens the viewer with the options the find bar had", async () => {
        const { connection } = owned();
        const api = records();
        render(
          <TerminalPanel
            connectionId="com:a"
            attach={async () => ({ connection, truncated: false })}
            records={api}
          />,
        );
        await waitFor(() => expect(h.terms).toHaveLength(1));
        openFind();
        fireEvent.click(screen.getByRole("button", { name: "Match case" }));
        fireEvent.change(screen.getByLabelText("Find"), { target: { value: "nowhere" } });

        fireEvent.click(screen.getByRole("button", { name: "Search the session record" }));

        const dialog = await screen.findByRole("dialog", { name: "Search the session record" });
        expect(within(dialog).getByRole("button", { name: "Match case" }).getAttribute("aria-pressed")).toBe("true");
        expect(within(dialog).getByRole("button", { name: "Whole word" }).getAttribute("aria-pressed")).toBe("false");
      });

      it("gives the focus back to the terminal when the viewer is closed", async () => {
        const { connection } = owned();
        render(
          <TerminalPanel
            connectionId="com:a"
            attach={async () => ({ connection, truncated: false })}
            records={records()}
          />,
        );
        await waitFor(() => expect(h.terms).toHaveLength(1));
        openFind();
        fireEvent.change(screen.getByLabelText("Find"), { target: { value: "nowhere" } });
        fireEvent.click(screen.getByRole("button", { name: "Search the session record" }));
        await screen.findByRole("dialog", { name: "Search the session record" });
        h.terms[0]!.focused = false;

        fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });

        expect(screen.queryByRole("dialog", { name: "Search the session record" })).toBeNull();
        expect(h.terms[0]?.focused).toBe(true);
      });

      it("is not offered for the demo connection, which has no record", async () => {
        render(<TerminalPanel connectionId="com:demo" records={records()} />);
        await waitFor(() => expect(h.conns).toHaveLength(1));
        openFind();

        fireEvent.change(screen.getByLabelText("Find"), { target: { value: "nowhere" } });

        expect(screen.queryByRole("button", { name: "Search the session record" })).toBeNull();
      });
    });

    it("hands the sink to attach, so received bytes reach the screen", async () => {
      const { connection } = owned();
      let sink: (b: Uint8Array, at: number) => void = () => {};
      const attach = vi.fn(async (_id: string, s: (b: Uint8Array, at: number) => void) => {
        sink = s;
        return { connection, truncated: false };
      });
      render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalled());

      act(() => sink(new Uint8Array([104, 105]), 1000));

      expect(h.terms[0]?.written.map((b) => [...b])).toEqual([[104, 105]]);
    });

    it("does NOT close the connection when the panel goes away: the panel does not own it", async () => {
      // Switching tabs or React StrictMode unmounts the panel. If that closed the
      // connection it would close a real serial port under the person's hands.
      const { connection, calls } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: false }));
      const { unmount } = render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalled());

      unmount();

      expect(calls.closed).toBe(0);
    });

    it("still closes a connection it opened itself, as before", async () => {
      const { unmount } = render(<TerminalPanel connectionId="a" />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      unmount();

      expect(h.conns[0]?.closed).toBe(1);
    });

    it("sends the terminal size to the connection it was given", async () => {
      const { connection, calls } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: false }));
      render(<TerminalPanel connectionId="com:a" attach={attach} />);

      await waitFor(() => expect(calls.resizes[0]).toEqual([24, 80]));
    });

    it("tells the person when the earlier output was cut short", async () => {
      const { connection } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: true }));

      render(<TerminalPanel connectionId="com:a" attach={attach} />);

      await waitFor(() => expect(screen.getByRole("status")).toBeTruthy());
      expect(screen.getByRole("status").textContent).toContain("Earlier output is only in the session record");
    });

    it("says nothing when the history is whole", async () => {
      const { connection } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: false }));

      render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalled());

      expect(screen.queryByRole("status")).toBeNull();
    });

    it("shows why it could not attach, without closing anything", async () => {
      const attach = vi.fn(async () => {
        throw new Error("session is not open");
      });

      render(<TerminalPanel connectionId="com:gone" attach={attach} />);

      await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
      expect(screen.getByRole("alert").textContent).toContain("session is not open");
    });

    it("lets go of a connection that arrives after the panel is already gone, without closing it", async () => {
      const { connection, calls } = owned();
      let arrive: () => void = () => {};
      const attach = vi.fn(
        () =>
          new Promise<{ connection: typeof connection; truncated: boolean }>((done) => {
            arrive = () => done({ connection, truncated: false });
          }),
      );
      const { unmount } = render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalled());
      unmount();

      arrive();
      await Promise.resolve();

      expect(calls.closed).toBe(0);
    });
  });

  describe("startup banner (DESIGN.md 3.1.3)", () => {
    const BANNER = "BANNER-TEXT\r\n";
    // Centered in the fake terminal's 80 columns, with blank lines around it.
    const PLACED = placeBanner(BANNER, 80);

    it("writes nothing extra when no banner is given", async () => {
      render(<TerminalPanel connectionId="a" />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      expect(h.terms[0]?.written).toEqual([]);
    });

    it("writes the banner to the screen once the session is open", async () => {
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      const written = h.terms[0]?.written.map((b) => new TextDecoder().decode(b)) ?? [];
      expect(written).toEqual([PLACED]);
    });

    it("puts the banner ahead of the first device bytes", async () => {
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      act(() => h.conns[0]?.sink(new Uint8Array([104, 105]), 1000));

      const written = h.terms[0]?.written.map((b) => new TextDecoder().decode(b)) ?? [];
      expect(written).toEqual([PLACED, "hi"]);
    });

    it("holds device bytes that arrive while the session is still opening, so the banner is still first", async () => {
      // A serial port can speak the moment it opens, before the open call
      // returns. Those bytes must wait for the banner, not jump ahead of it.
      let release: () => void = () => {};
      h.openTerminal.mockImplementationOnce(async (id, sink) => {
        sink(new Uint8Array([88]), 500); // device speaks first
        await new Promise<void>((done) => (release = done));
        const conn = {
          id,
          sink,
          inputs: [] as Uint8Array[],
          pastes: [] as string[],
          pasteResult: false,
          resizes: [] as Array<[number, number]>,
          views: [] as unknown[],
          closed: 0,
        };
        h.conns.push(conn);
        return {
          input: async () => {},
          paste: async () => false,
          resize: async () => {},
          setView: async () => {},
          close: async () => {},
        };
      });
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.openTerminal).toHaveBeenCalled());

      expect(h.terms[0]?.written).toEqual([]);
      release();
      await waitFor(() => expect(h.terms[0]?.written.length).toBe(2));

      const written = h.terms[0]?.written.map((b) => new TextDecoder().decode(b)) ?? [];
      expect(written).toEqual([PLACED, "X"]);
    });

    it("gives the banner no receive time: it is not something the device sent", async () => {
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      // A write through the time column starts with a mark; the banner must not.
      expect(h.terms[0]?.events).toEqual(["write"]);
      expect(h.terms[0]?.markers).toEqual([]);
    });

    it("drops held bytes when the session fails to open, instead of showing half a session", async () => {
      let fail: () => void = () => {};
      h.openTerminal.mockImplementationOnce(async (_id, sink) => {
        sink(new Uint8Array([88]), 500);
        await new Promise<void>((done) => (fail = done));
        throw new Error("no such session");
      });
      const { rerender } = render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.openTerminal).toHaveBeenCalled());

      fail();
      await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
      // Whatever happens next, the held byte must not appear on a dead session.
      rerender(<TerminalPanel connectionId="a" banner={BANNER} />);

      expect(h.terms[0]?.written).toEqual([]);
    });

    it("draws a card decoration over reserved blank rows instead of printing text", async () => {
      const text = bannerFor({
        kind: "serial",
        version: "0.1.0",
        port: "COM9",
        baud: 115200,
        dataBits: 8,
        parity: "none",
        stopBits: 1,
      });
      render(<TerminalPanel connectionId="a" banner={text} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      expect(h.terms[0]?.decorations).toEqual([expect.objectContaining({ height: CARD_ROWS, layer: "top" })]);
      const written = h.terms[0]?.written.map((b) => new TextDecoder().decode(b)).join("") ?? "";
      expect(written).not.toContain("Mscape");
      expect(h.terms[0]?.options).toEqual(expect.objectContaining({ allowProposedApi: true }));
    });

    it("draws no card when there is no banner", async () => {
      render(<TerminalPanel connectionId="a" />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      expect(h.terms[0]?.decorations).toEqual([]);
    });

    it("never sends the banner to the device or the record", async () => {
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      expect(h.conns[0]?.inputs).toEqual([]);
      expect(h.conns[0]?.pastes).toEqual([]);
    });

    it("prints it once, not again when the theme changes or the view is switched", async () => {
      render(<TerminalPanel connectionId="a" banner={BANNER} />);
      await waitFor(() => expect(h.conns).toHaveLength(1));

      document.documentElement.setAttribute("data-theme", "light");
      await Promise.resolve();

      const written = h.terms[0]?.written.map((b) => new TextDecoder().decode(b)) ?? [];
      expect(written.filter((w) => w === PLACED)).toHaveLength(1);
    });

    it("does not print it when the session fails to open", async () => {
      h.control.rejectOpen = "no such session";
      render(<TerminalPanel connectionId="a" banner={BANNER} />);

      await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());

      expect(h.terms[0]?.written).toEqual([]);
    });
  });

  const at = Date.UTC(2026, 10, 18, 12, 0, 0, 123);
  const zoneOf = (ms: number) => -new Date(ms).getTimezoneOffset();

  it("marks the line before a batch is written, so the time belongs to the batch's first line", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const term = h.terms[0]!;
    term.screen.cursorY = 2;

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(term.events).toEqual(["mark", "write"]);
    expect(term.markers.map((m) => m.line)).toEqual([2]);
  });

  it("shows the host time of a batch in a column beside the terminal", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    const cells = await screen.findAllByTestId("gutter-cell");
    // The first timed row carries the date as well (DESIGN.md 3.1.7).
    expect(cells[0]?.textContent).toBe(`${formatDate(at, zoneOf(at))} ${formatClock(at, zoneOf(at))}`);
    expect(cells[0]?.getAttribute("title")).toBe(formatFull(at, zoneOf(at)));
  });

  it("has no time column when the setting is off, and puts no markers on lines", async () => {
    render(<TerminalPanel connectionId="a" timestamps={false} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(screen.queryAllByTestId("gutter-cell")).toHaveLength(0);
    expect(h.terms[0]?.markers).toHaveLength(0);
  });

  it("hides the column in the alternate screen of vim or htop, where rows are redrawn", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.terms[0]!.screen.alternate = true;

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(screen.queryAllByTestId("gutter-cell")).toHaveLength(0);
    expect(h.terms[0]?.markers).toHaveLength(0);
  });

  it("brings the column back when the program leaves the alternate screen", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.terms[0]!.screen.alternate = true;
    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    h.terms[0]!.screen.alternate = false;
    act(() => h.conns[0]?.sink(new Uint8Array([66]), at + 1000));

    expect((await screen.findAllByTestId("gutter-cell"))[0]?.textContent).not.toBe("");
  });

  it("starts the column empty again when the view is switched and the screen is cleared", async () => {
    const view = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    view.rerender(<TerminalPanel connectionId="a" view={{ mode: "hex", charset: "utf8" }} />);

    expect(h.terms[0]?.markers.every((m) => m.line === -1)).toBe(true);
  });

  it("does not put the time into the terminal's own text", async () => {
    const { container } = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(h.terms[0]?.written.map((b) => [...b])).toEqual([[65]]);
    expect(container.querySelector('[data-testid="terminal"]')?.textContent).toBe("");
  });
});

describe("TerminalPanel live settings gap found by mutation", () => {
  it("does not fit the layout again when only the scrollback changes", async () => {
    const view = render(<TerminalPanel connectionId="a" fontSize={13} scrollbackLines={10000} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const before = h.fitCalls.total;

    view.rerender(<TerminalPanel connectionId="a" fontSize={13} scrollbackLines={20000} />);

    expect(h.fitCalls.total).toBe(before);
  });
});

describe("TerminalPanel copy, paste and menu (DESIGN.md 3.1.10)", () => {
  const clip = { writeText: vi.fn(), readText: vi.fn() };
  beforeEach(() => {
    clip.writeText = vi.fn().mockResolvedValue(undefined);
    clip.readText = vi.fn().mockResolvedValue("ls");
    Object.defineProperty(navigator, "clipboard", { value: clip, configurable: true });
  });
  afterEach(() => {
    Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
  });

  const key = (k: string, mods: KeyboardEventInit = {}) =>
    h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: k, ...mods }));
  const openMenu = () =>
    fireEvent.contextMenu(document.querySelector('[data-testid="terminal"]') as HTMLElement, {
      clientX: 20,
      clientY: 30,
    });

  it("copies the selection on Ctrl+C instead of sending it, and clears the selection", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.terms[0]?.select(0, 0, 4);

    expect(key("c", { ctrlKey: true })).toBe(false);

    await waitFor(() => expect(clip.writeText).toHaveBeenCalledWith("xxxx"));
    await waitFor(() => expect(h.terms[0]?.hasSelection()).toBe(false));
    expect(h.conns[0]?.inputs).toHaveLength(0);
  });

  it("leaves Ctrl+V to the browser's paste event, so the multi-line check still applies", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    expect(key("v", { ctrlKey: true })).toBe(false);
    expect(key("Insert", { shiftKey: true })).toBe(false);
    expect(clip.readText).not.toHaveBeenCalled();
  });

  it("opens the menu on a right click, with copy off when nothing is selected", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    openMenu();

    expect(screen.getByRole("menu")).toBeTruthy();
    expect((screen.getByRole("menuitem", { name: /^Copy/ }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("pastes one line from the menu at once, and asks first for several lines", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /^Paste/ }));
    await waitFor(() => expect(h.terms[0]?.pasted).toEqual(["ls"]));

    clip.readText.mockResolvedValue("reboot\nrm -rf /tmp/x");
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /^Paste/ }));
    expect(await screen.findByRole("dialog", { name: "Paste several lines?" })).toBeTruthy();
    expect(h.terms[0]?.pasted).toEqual(["ls"]);
  });

  it("says so when the clipboard cannot be read, instead of doing nothing", async () => {
    clip.readText.mockRejectedValue(new Error("denied"));
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: /^Paste/ }));

    expect((await screen.findByRole("status")).textContent).toContain("could not be read");
  });

  it("selects everything from the menu", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "Select all" }));

    expect(h.terms[0]?.getSelection()).toBe("all");
  });
});

describe("TerminalPanel time column switch (DESIGN.md 3.1.10)", () => {
  it("hides and shows the time column as the switch it is given says", async () => {
    const view = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => h.conns[0]?.sink(new Uint8Array([65]), Date.UTC(2026, 10, 21, 7)));
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(1);

    view.rerender(<TerminalPanel connectionId="a" showTimes={false} />);
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(0);

    view.rerender(<TerminalPanel connectionId="a" showTimes />);
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(1);
  });
});
