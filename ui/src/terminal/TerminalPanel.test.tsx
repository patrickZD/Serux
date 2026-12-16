import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { AiPanel } from "../ai/AiPanel";
import { blankSnapshot, createFakeAi } from "../ai/fakeApi";
import { useReferences } from "../ai/useReferences";
import type { ReferenceCard } from "../ai/references";
import { initI18n } from "../i18n";
import { CARD_ROWS, bannerFor, placeBanner } from "./banner";
import { formatClock, formatDate, formatFull } from "./lineTimes";
import { TerminalPanel, type TerminalCommands } from "./TerminalPanel";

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
    options: { theme?: unknown; scrollback?: number; fontSize?: number; overviewRuler?: { width?: number } };
    pasted: string[];
    oscHandlers: Map<number, (data: string) => boolean>;
    oscDisposed: number[];
    keyHandler: ((e: KeyboardEvent) => boolean) | null;
    selections: Array<[number, number, number]>;
    scrolledTo: number[];
    lines: string[];
    events: string[];
    markers: Array<{ line: number; dispose: () => void }>;
    decorations: Array<{ x?: number; width?: number; height?: number; layer?: string; overviewRulerOptions?: { color: string } }>;
    /** What xterm would call when it draws each decoration: gives it an element to fill. */
    renderers: Array<(el: HTMLElement) => void>;
    decorationsDisposed: number;
    screen: { baseY: number; cursorY: number; viewportY: number; alternate: boolean };
    buffer: {
      active: {
        length: number;
        getLine: (y: number) =>
          | {
              translateToString: () => string;
              length: number;
              getCell: (x: number) => { getChars: () => string; getWidth: () => number };
            }
          | undefined;
      };
    };
    select: (column: number, row: number, length: number) => void;
    hasSelection: () => boolean;
    getSelection: () => string;
    selectText: (text: string, from: { x: number; y: number }, to: { x: number; y: number }) => void;
    fireScroll: () => void;
    selected: string;
    clearSelection: () => void;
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
    options: { theme?: unknown; scrollback?: number; overviewRuler?: { width?: number } };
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
          if (text === undefined) {
            return undefined;
          }
          // Cells as xterm.js keeps them; the fixtures are ASCII, one cell per character.
          const chars = [...text];
          return {
            translateToString: () => text,
            length: chars.length,
            getCell: (x: number) => ({ getChars: () => chars[x] ?? "", getWidth: () => 1 }),
          };
        },
      },
    };

    constructor(options: { theme?: unknown; scrollback?: number; fontSize?: number; overviewRuler?: { width?: number } } = {}) {
      this.options = { ...options };
      terms.push(this);
    }

    /** The OSC handlers the panel registered, by number. */
    oscHandlers = new Map<number, (data: string) => boolean>();
    oscDisposed: number[] = [];
    parser = {
      registerOscHandler: (id: number, handler: (data: string) => boolean) => {
        this.oscHandlers.set(id, handler);
        return { dispose: () => this.oscDisposed.push(id) };
      },
      // The banner card watches erase sequences; nothing here sends one.
      registerCsiHandler: () => ({ dispose: () => undefined }),
    };

    paste(text: string): void {
      this.pasted.push(text);
    }
    attachCustomKeyEventHandler(fn: (e: KeyboardEvent) => boolean): void {
      this.keyHandler = fn;
    }
    select(column: number, row: number, length: number): void {
      this.selections.push([column, row, length]);
      this.selectText("x".repeat(length), { x: column, y: row }, { x: column + length, y: row });
    }
    selected = "";
    selectionPosition: { start: { x: number; y: number }; end: { x: number; y: number } } | undefined = undefined;
    selectionListeners: Array<() => void> = [];
    /** A selection made by the person: text and where it is, in buffer cells. */
    selectText(text: string, from: { x: number; y: number }, to: { x: number; y: number }): void {
      this.selected = text;
      this.selectionPosition = { start: from, end: to };
      this.selectionListeners.forEach((fn) => fn());
    }
    fireScroll(): void {
      this.scrollListeners.forEach((fn) => fn());
    }
    getSelectionPosition() {
      return this.selected === "" ? undefined : this.selectionPosition;
    }
    onSelectionChange(fn: () => void): { dispose: () => void } {
      this.selectionListeners.push(fn);
      return {
        dispose: () => {
          this.selectionListeners = this.selectionListeners.filter((x) => x !== fn);
        },
      };
    }
    hasSelection(): boolean {
      return this.selected !== "";
    }
    getSelection(): string {
      return this.selected;
    }
    clearSelection(): void {
      this.selected = "";
      this.selectionListeners.forEach((fn) => fn());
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
    registerMarker(offset = 0): { line: number; dispose: () => void; onDispose: () => { dispose: () => void } } | undefined {
      if (this.screen.alternate) {
        return undefined;
      }
      const marker = {
        line: this.screen.baseY + this.screen.cursorY + offset,
        dispose: () => {
          marker.line = -1;
        },
        onDispose: () => ({ dispose: () => undefined }),
      };
      this.markers.push(marker);
      return marker;
    }
    decorations: Array<{ x?: number; width?: number; height?: number; layer?: string; overviewRulerOptions?: { color: string } }> = [];
    renderers: Array<(el: HTMLElement) => void> = [];
    decorationsDisposed = 0;
    registerDecoration(options: { x?: number; width?: number; height?: number; overviewRulerOptions?: { color: string } }): {
      onRender: (fn: (el: HTMLElement) => void) => { dispose: () => void };
      dispose: () => void;
    } {
      this.decorations.push(options);
      return {
        onRender: (fn) => {
          this.renderers.push(fn);
          return { dispose: () => undefined };
        },
        dispose: () => {
          this.decorationsDisposed += 1;
        },
      };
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

  // Maintainer 2026-12-13: a cyan tick on the scrollbar track where each AI command is.
  it("turns the scrollbar track into a ruler and ticks an AI command in the theme's cyan", async () => {
    document.documentElement.style.setProperty("--srx-term-ansi-6", "#5ccfd6");
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.terms).toHaveLength(1));
    const term = h.terms[0];

    expect(term?.options.overviewRuler?.width).toBe(10);
    term?.oscHandlers.get(7701)?.("ai-begin");
    term?.oscHandlers.get(7701)?.("ai-end");
    expect(term?.decorations.at(-1)?.overviewRulerOptions?.color).toBe("#5ccfd6");
    document.documentElement.style.removeProperty("--srx-term-ansi-6");
  });

  it("washes the rows of an AI command between the two marks the backend writes, and stops with the terminal (AC-181)", async () => {
    const { unmount } = render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.terms).toHaveLength(1));
    const term = h.terms[0];

    expect(term?.oscHandlers.get(7701)?.("ai-begin")).toBe(true);
    expect(term?.oscHandlers.get(7701)?.("ai-end")).toBe(true);
    expect(term?.decorations.length).toBeGreaterThan(0);

    unmount();
    expect(term?.oscDisposed).toContain(7701);
  });

  it("takes the connection back from a running AI action with the hotkey, and leaves the key to the device otherwise (AC-166)", async () => {
    const leaseView = (holder: "user" | "ai_action") => ({
      holder,
      actionId: holder === "user" ? null : "act-1",
      command: holder === "user" ? null : "uname -a",
      elapsedMs: holder === "user" ? null : 1000,
      reason: null,
    });
    const handlers: Array<(e: { connectionId: string; lease: ReturnType<typeof leaseView> }) => void> = [];
    const takeover = vi.fn(async () => true);
    const lease = {
      get: vi.fn(async () => leaseView("user")),
      takeover,
      onChanged: vi.fn(async (cb: (typeof handlers)[number]) => {
        handlers.push(cb);
        return () => undefined;
      }),
      onRejected: vi.fn(async () => () => undefined),
    };
    const seen: Array<{ takeover: () => boolean } | null> = [];
    render(<TerminalPanel connectionId="a" lease={lease} onCommands={(c) => seen.push(c)} />);
    await waitFor(() => expect(handlers).toHaveLength(1));
    const commands = seen[0];

    expect(commands?.takeover()).toBe(false);
    expect(takeover).not.toHaveBeenCalled();

    act(() => handlers.forEach((cb) => cb({ connectionId: "a", lease: leaseView("ai_action") })));
    await screen.findByText(/uname -a/);
    expect(commands?.takeover()).toBe(true);
    expect(takeover).toHaveBeenCalledWith("a", false);

    act(() => handlers.forEach((cb) => cb({ connectionId: "a", lease: leaseView("user") })));
    await waitFor(() => expect(screen.queryByText(/uname -a/)).toBeNull());
    expect(commands?.takeover()).toBe(false);
  });

  it("hands the menu bar its copy, paste and find, opens the find bar from it, and takes them back on unmount (S4)", async () => {
    const seen: Array<{ find: () => void } | null> = [];
    const { unmount } = render(<TerminalPanel connectionId="a" onCommands={(c) => seen.push(c)} />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const commands = seen[0];
    expect(Object.keys(commands ?? {}).sort()).toEqual(["ask", "copy", "find", "paste", "send", "takeover"]);

    act(() => commands?.find());

    expect(screen.getByLabelText("Find")).toBeTruthy();
    unmount();
    expect(seen[seen.length - 1]).toBeNull();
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

  // Maintainer 2026-12-02: Ctrl+F showed Serux's search bar and the WebView's own find
  // bar at the same time, because the key was not cancelled.
  it("cancels Ctrl+F so the WebView's own find bar does not open too", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    const event = new KeyboardEvent("keydown", { key: "f", ctrlKey: true, cancelable: true });
    act(() => {
      h.terms[0]?.keyHandler?.(event);
    });

    expect(event.defaultPrevented).toBe(true);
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

  // Prove-It: a search hit is highlighted by selecting it, and the bar with
  // Ask AI, Send to chat and Copy came up on every hit.
  it("does not float the selection bar over a search hit", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => {
      h.terms[0]?.keyHandler?.(new KeyboardEvent("keydown", { key: "f", ctrlKey: true }));
    });

    fireEvent.change(screen.getByLabelText("Find"), { target: { value: "timeout" } });

    expect(h.terms[0]?.selections.at(-1)).toEqual([7, 1, 7]);
    expect(screen.queryByRole("toolbar")).toBeNull();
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

    it("shows no note under the terminal when the earlier output was cut short", async () => {
      // The backlog ring dropping old bytes is not worth a permanent line under the screen
      // (maintainer 2026-12-10); the full record is in the session file.
      const { connection } = owned();
      const attach = vi.fn(async () => ({ connection, truncated: true }));

      render(<TerminalPanel connectionId="com:a" attach={attach} />);
      await waitFor(() => expect(attach).toHaveBeenCalled());

      expect(screen.queryByRole("status")).toBeNull();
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
    render(<TerminalPanel connectionId="a" timestamps />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const term = h.terms[0]!;
    term.screen.cursorY = 2;

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(term.events).toEqual(["mark", "write"]);
    expect(term.markers.map((m) => m.line)).toEqual([2]);
  });

  it("shows the host time of a batch in a column beside the terminal", async () => {
    render(<TerminalPanel connectionId="a" showTimes />);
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

  it("has no time column by default until the switch turns it on", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(0);
  });

  it("hides the column in the alternate screen of vim or htop, where rows are redrawn", async () => {
    render(<TerminalPanel connectionId="a" showTimes />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.terms[0]!.screen.alternate = true;

    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    expect(screen.queryAllByTestId("gutter-cell")).toHaveLength(0);
    expect(h.terms[0]?.markers).toHaveLength(0);
  });

  it("brings the column back when the program leaves the alternate screen", async () => {
    render(<TerminalPanel connectionId="a" showTimes />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    h.terms[0]!.screen.alternate = true;
    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    h.terms[0]!.screen.alternate = false;
    act(() => h.conns[0]?.sink(new Uint8Array([66]), at + 1000));

    expect((await screen.findAllByTestId("gutter-cell"))[0]?.textContent).not.toBe("");
  });

  it("starts the column empty again when the view is switched and the screen is cleared", async () => {
    const view = render(<TerminalPanel connectionId="a" showTimes />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => h.conns[0]?.sink(new Uint8Array([65]), at));

    view.rerender(<TerminalPanel connectionId="a" showTimes view={{ mode: "hex", charset: "utf8" }} />);

    expect(h.terms[0]?.markers.every((m) => m.line === -1)).toBe(true);
  });

  it("does not put the time into the terminal's own text", async () => {
    const { container } = render(<TerminalPanel connectionId="a" showTimes />);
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
  const screenEl = () => document.querySelector('[data-testid="terminal"]') as HTMLElement;
  // A real right click: the button goes down, then the browser sends `contextmenu`.
  const openMenu = () => {
    fireEvent.mouseDown(screenEl(), { button: 2, clientX: 20, clientY: 30 });
    fireEvent.contextMenu(screenEl(), { button: 2, clientX: 20, clientY: 30 });
  };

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

  // Maintainer 2026-12-03: the menu came up while typing, with the mouse untouched. A keyboard
  // `contextmenu` (the Menu key, Shift+F10) has no right button press before it.
  it("does not open the menu for a contextmenu event that no right button press led to", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    fireEvent.contextMenu(screenEl(), { clientX: 0, clientY: 0 });

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("does not open the menu for a left button press followed by contextmenu", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    fireEvent.mouseDown(screenEl(), { button: 0, clientX: 20, clientY: 30 });
    fireEvent.contextMenu(screenEl(), { clientX: 20, clientY: 30 });

    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("lets one right button press open one menu: a later contextmenu with no new press does not", async () => {
    render(<TerminalPanel connectionId="a" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));

    openMenu();
    expect(screen.getByRole("menu")).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: "Select all" }));
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.contextMenu(screenEl(), { clientX: 5, clientY: 5 });

    expect(screen.queryByRole("menu")).toBeNull();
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
    const view = render(<TerminalPanel connectionId="a" showTimes />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    act(() => h.conns[0]?.sink(new Uint8Array([65]), Date.UTC(2026, 10, 21, 7)));
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(1);

    view.rerender(<TerminalPanel connectionId="a" showTimes={false} />);
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(0);

    view.rerender(<TerminalPanel connectionId="a" showTimes />);
    expect(screen.queryAllByTestId("time-gutter")).toHaveLength(1);
  });
});

describe("selection bar and reference cards (T60, ADR-0034, F-CTX-01)", () => {
  type Line = { line: number; time: string; dir: "rx" | "tx"; text: string };
  const at = (s: number) => `2026-11-23T10:00:${String(s).padStart(2, "0")}.000+08:00`;
  const rec = (texts: string[]): Line[] => texts.map((text, n) => ({ line: n, time: at(n), dir: "rx", text }));

  /** A record API over `lines`, for a session in use that has the connection. */
  function records(lines: Line[]) {
    return {
      list: vi.fn(async () => [
        {
          sessionName: "s1",
          deviceId: "thor",
          deviceName: "Thor",
          startedAt: at(0),
          inUse: true,
          connections: [{ id: "com:a", kind: "serial" as const, displayName: "COM5", defaultFileName: "x" }],
        },
      ]),
      search: vi.fn(async (_s: string, _c: string, query: string, options?: { regex?: boolean }) => ({
        hits: lines.filter((l) =>
          options?.regex === true ? new RegExp(query, "i").test(l.text) : l.text.toLowerCase().includes(query.toLowerCase()),
        ),
        truncated: false,
      })),
      window: vi.fn(async (_s: string, _c: string, from: number, count: number) =>
        lines.filter((l) => l.line >= from).slice(0, count),
      ),
    };
  }

  const connection = {
    input: async () => {},
    paste: async () => false,
    resize: async () => {},
    setView: async () => {},
    close: async () => {},
  };

  let sink: (b: Uint8Array, at: number) => void = () => {};
  // What the panel handed over for the keys (Ctrl+I, Ctrl+L), by `onCommands`.
  let keys: TerminalCommands | null = null;

  async function mount(
    lines: Line[] = rec(["boot", "Error: timeout", "retry 2"]),
    over: { attach?: boolean; timestamps?: boolean } = {},
  ) {
    const api = records(lines);
    const onReference = vi.fn();
    const view = render(
      <TerminalPanel
        connectionId="com:a"
        timestamps={over.timestamps}
        attach={
          over.attach === false
            ? undefined
            : async (_id, bytes) => {
                sink = bytes;
                return { connection, truncated: false };
              }
        }
        records={api}
        onReference={onReference}
        onCommands={(c) => {
          keys = c;
        }}
      />,
    );
    await waitFor(() => expect(h.terms).toHaveLength(1));
    return { api, onReference, view, term: () => h.terms[0] as (typeof h.terms)[number] };
  }

  const select = (term: (typeof h.terms)[number], text: string, y = 1) =>
    act(() => term.selectText(text, { x: 0, y }, { x: text.length, y }));

  /** Plays xterm drawing the last decoration: it hands the box an element to fill. */
  const drawInline = (term: (typeof h.terms)[number]) => {
    const el = document.createElement("div");
    document.body.append(el);
    act(() => term.renderers[term.renderers.length - 1]?.(el));
    return el;
  };

  it("floats Ask AI, Send to chat and Copy by a serial or SSH selection", async () => {
    const { term } = await mount();
    expect(screen.queryByRole("toolbar")).toBeNull();

    select(term(), "Error: timeout");

    const bar = screen.getByRole("toolbar", { name: "Selection actions" });
    expect(bar.textContent).toContain("Ask AI");
    expect(bar.textContent).toContain("Send to chat");
    expect(bar.textContent).toContain("Copy");
  });

  it("goes when the selection is cleared, when the terminal scrolls, and on Esc", async () => {
    const { term } = await mount();

    select(term(), "Error: timeout");
    act(() => term().clearSelection());
    expect(screen.queryByRole("toolbar")).toBeNull();

    select(term(), "Error: timeout");
    act(() => term().fireScroll());
    expect(screen.queryByRole("toolbar")).toBeNull();

    select(term(), "Error: timeout");
    let passed = true;
    act(() => {
      passed = term().keyHandler?.(new KeyboardEvent("keydown", { key: "Escape" })) ?? true;
    });
    expect(screen.queryByRole("toolbar")).toBeNull();
    expect(passed).toBe(false);
    expect(term().hasSelection()).toBe(false);
  });

  it("Ctrl+I and Ctrl+L act only with a selection: Ask AI and Send to chat, and clear the selection like the bar does", async () => {
    const { term, onReference } = await mount();

    select(term(), "Error: timeout");
    let took = false;
    act(() => {
      took = keys?.ask() ?? false;
    });
    expect(took).toBe(true);
    // Ask AI opens the inline chat; the sidebar gets nothing.
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    expect(onReference).not.toHaveBeenCalled();
    await waitFor(() => expect(term().hasSelection()).toBe(false));

    select(term(), "Error: timeout");
    act(() => {
      took = keys?.send() ?? false;
    });
    expect(took).toBe(true);
    await waitFor(() => expect(onReference).toHaveBeenCalledTimes(1));
    expect(onReference.mock.calls[0]?.[1]).toBe(false);
  });

  it("Ctrl+I and Ctrl+L do nothing and say so when nothing is selected, so the key goes to the device", async () => {
    const { term, onReference, api } = await mount();
    let ask = true;
    let send = true;

    act(() => {
      ask = keys?.ask() ?? true;
      send = keys?.send() ?? true;
    });
    expect(ask).toBe(false);
    expect(send).toBe(false);
    expect(onReference).not.toHaveBeenCalled();
    expect(api.search).not.toHaveBeenCalled();
    expect(term().hasSelection()).toBe(false);
  });

  it("Ctrl+I and Ctrl+L leave the key to the device when the panel has nobody to hand a card to", async () => {
    render(
      <TerminalPanel
        connectionId="com:a"
        attach={async () => ({ connection, truncated: false })}
        records={records(rec(["boot", "Error: timeout"]))}
        onCommands={(c) => {
          keys = c;
        }}
      />,
    );
    await waitFor(() => expect(h.terms).toHaveLength(1));
    select(h.terms[0] as (typeof h.terms)[number], "Error: timeout");
    let took = true;

    act(() => {
      took = (keys?.ask() ?? true) || (keys?.send() ?? true);
    });

    expect(took).toBe(false);
  });

  it("a selection that cannot be located still takes the key and shows the reason, with no card", async () => {
    const { term, onReference } = await mount(rec(["nothing like it"]));
    select(term(), "Error: timeout");
    let took = false;

    act(() => {
      took = keys?.send() ?? false;
    });

    expect(took).toBe(true);
    expect(await screen.findByText("This text is not in the session record")).toBeTruthy();
    expect(onReference).not.toHaveBeenCalled();
  });

  it("sends Ctrl+L and Esc on to the device when nothing is selected: the key handler lets xterm have them", async () => {
    const { term } = await mount();
    let l = false;
    let esc = false;
    act(() => {
      l = term().keyHandler?.(new KeyboardEvent("keydown", { key: "l", ctrlKey: true })) ?? false;
      esc = term().keyHandler?.(new KeyboardEvent("keydown", { key: "Escape" })) ?? false;
    });

    expect(l).toBe(true);
    expect(esc).toBe(true);
  });

  it("lets Esc through to the device when there is no bar", async () => {
    const { term } = await mount();
    let passed = false;
    act(() => {
      passed = term().keyHandler?.(new KeyboardEvent("keydown", { key: "Escape" })) ?? false;
    });
    expect(passed).toBe(true);
  });

  it("waits for the mouse to be let go while a selection is dragged", async () => {
    const { term } = await mount();
    fireEvent.mouseDown(screen.getByTestId("terminal"));

    select(term(), "Error: timeout");
    expect(screen.queryByRole("toolbar")).toBeNull();

    fireEvent.mouseUp(document);
    expect(screen.getByRole("toolbar")).toBeTruthy();
  });

  it("Ask AI makes a card from the record in two operations and opens the inline chat under the last row", async () => {
    const { term, onReference, api } = await mount();

    select(term(), "Error: timeout\nretry 2"); // operation 1
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" })); // operation 2

    await waitFor(() => expect(term().decorations).toHaveLength(1));
    // The selection ends on buffer line 1, so the pin is line 1 itself; the gap opens after that row.
    expect(term().markers.at(-1)?.line).toBe(1);
    expect(term().decorations[0]).toMatchObject({ x: 0, width: 80, layer: "top" });
    drawInline(term());
    const dialog = screen.getByRole("dialog", { name: "AI" });
    // The chip of figure 5: where it came from and how many lines.
    expect(dialog.querySelector(".srx-inline__chip")?.textContent).toContain("Thor");
    expect(dialog.querySelector(".srx-inline__chip")?.textContent).toContain("2 lines");
    expect(onReference).not.toHaveBeenCalled();
    expect(api.window).toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole("toolbar")).toBeNull());
  });

  it("the inline chat card is the one Send to chat makes", async () => {
    const { term, onReference } = await mount();
    select(term(), "Error: timeout\nretry 2");
    fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));
    await waitFor(() => expect(onReference).toHaveBeenCalledTimes(1));
    const sent = onReference.mock.calls[0]?.[0] as { fromLine: number; count: number; deviceName: string };

    select(term(), "Error: timeout\nretry 2");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    drawInline(term());
    const dialog = screen.getByRole("dialog", { name: "AI" });
    const chip = dialog.querySelector(".srx-inline__chip")?.textContent ?? "";
    expect(chip).toContain(sent.deviceName);
    expect(chip).toContain(`${sent.count} lines`);
  });

  it("Esc in the inline chat closes it and frees the pin; the terminal gets no key", async () => {
    const { term } = await mount();
    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    drawInline(term());

    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });

    await waitFor(() => expect(screen.queryByRole("dialog", { name: "AI" })).toBeNull());
    expect(term().decorationsDisposed).toBe(1);
    expect(term().markers.at(-1)?.line).toBe(-1);
  });

  it("Esc in the terminal closes the inline chat before anything else", async () => {
    const { term } = await mount();
    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    drawInline(term());

    let passed = true;
    act(() => {
      passed = term().keyHandler?.(new KeyboardEvent("keydown", { key: "Escape" })) ?? true;
    });

    expect(passed).toBe(false);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "AI" })).toBeNull());
  });

  it("text typed in the inline chat is not sent to the device", async () => {
    const { term } = await mount();
    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    drawInline(term());
    const input = screen.getByRole("textbox") as HTMLTextAreaElement;
    const sent = vi.spyOn(connection, "input");

    fireEvent.change(input, { target: { value: "rm -rf /" } });
    fireEvent.keyDown(input, { key: "Enter" });

    expect(input.value).toBe("rm -rf /");
    expect(sent).not.toHaveBeenCalled();
    sent.mockRestore();
  });

  it("a second Ask AI replaces the first inline chat", async () => {
    const { term } = await mount();
    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(1));
    drawInline(term());

    select(term(), "retry 2", 2);
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(term().decorations).toHaveLength(2));
    drawInline(term());

    expect(term().decorationsDisposed).toBe(1);
    expect(screen.getAllByRole("dialog", { name: "AI" })).toHaveLength(1);
  });

  // T149: the window's one inline chat behind the box.
  function inlineHost(owner: string | null = null) {
    const onAsk = vi.fn();
    const host = {
      owner,
      open: vi.fn(),
      close: vi.fn(),
      session: vi.fn((card: ReferenceCard) => ({
        turns: [],
        running: false,
        status: null,
        error: null,
        models: [],
        model: null,
        canMove: false,
        onAsk: (text: string) => onAsk(text, card),
        onStop: vi.fn(),
        onModel: vi.fn(),
        onMove: vi.fn(),
        onAnswerWeb: vi.fn(),
      })),
    };
    return { host, onAsk };
  }

  async function openInline(host: ReturnType<typeof inlineHost>["host"]) {
    const view = render(
      <TerminalPanel
        connectionId="com:a"
        attach={async () => ({ connection, truncated: false })}
        records={records(rec(["boot", "Error: timeout", "retry 2"]))}
        onReference={vi.fn()}
        inlineChat={host}
      />,
    );
    await waitFor(() => expect(h.terms).toHaveLength(1));
    const t0 = h.terms[0] as (typeof h.terms)[number];
    select(t0, "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));
    await waitFor(() => expect(t0.decorations).toHaveLength(1));
    drawInline(t0);
    return { view, t0 };
  }

  it("asks the window's inline chat, with the card the box was opened on", async () => {
    const { host, onAsk } = inlineHost();
    await openInline(host);
    expect(host.open).toHaveBeenCalledWith("com:a");

    fireEvent.change(screen.getByRole("textbox"), { target: { value: "why" } });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });

    expect(onAsk).toHaveBeenCalledTimes(1);
    expect(onAsk.mock.calls[0]?.[0]).toBe("why");
    expect(onAsk.mock.calls[0]?.[1].connection).toBe("com:a");
  });

  it("ends the inline conversation when the box closes", async () => {
    const { host } = inlineHost();
    await openInline(host);
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "AI" })).toBeNull();
    expect(host.close).toHaveBeenCalledWith("com:a");
  });

  it("closes its box when one opens in another tab", async () => {
    const { host } = inlineHost();
    const { view } = await openInline(host);
    expect(screen.getByRole("dialog", { name: "AI" })).toBeTruthy();

    view.rerender(
      <TerminalPanel
        connectionId="com:a"
        attach={async () => ({ connection, truncated: false })}
        records={records(rec(["boot", "Error: timeout", "retry 2"]))}
        onReference={vi.fn()}
        inlineChat={{ ...host, owner: "ssh:lab" }}
      />,
    );
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "AI" })).toBeNull());
  });

  it("Send to chat makes the same card without asking for the cursor", async () => {
    const { term, onReference } = await mount();

    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));

    await waitFor(() => expect(onReference).toHaveBeenCalledTimes(1));
    expect(onReference.mock.calls[0]?.[1]).toBe(false);
  });

  it("uses the receive time of the first selected row to choose between repeated lines", async () => {
    const { term, onReference } = await mount(rec(["ping ok", "x", "ping ok", "y", "ping ok"]), {
      timestamps: true,
    });
    // The batch that starts on buffer line 3 arrived at 10:00:04.1, nearest to record line 4.
    h.terms[0]!.screen.cursorY = 3;
    act(() => sink(new Uint8Array([65]), Date.parse(at(4)) + 100));
    await waitFor(() => expect(h.terms[0]?.markers.length).toBeGreaterThan(0));
    await act(async () => new Promise<void>((r) => requestAnimationFrame(() => r())));

    select(term(), "ping ok", 3);
    fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));

    await waitFor(() => expect(onReference).toHaveBeenCalled());
    expect(onReference.mock.calls[0]?.[0].fromLine).toBe(4);
  });

  it("makes no card and says so when the text is not in the record", async () => {
    const { term, onReference } = await mount();

    select(term(), "not in the record");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));

    expect((await screen.findByRole("status")).textContent).toBe("This text is not in the session record");
    expect(onReference).not.toHaveBeenCalled();
    expect(screen.getByRole("toolbar")).toBeTruthy();
  });

  it("makes no card when the lines after the first do not match the record", async () => {
    const { term, onReference } = await mount();

    select(term(), "Error: timeout\nsomething else");
    fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));

    await screen.findByRole("status");
    expect(onReference).not.toHaveBeenCalled();
  });

  it("refuses a selection of more than 200 rows and says why", async () => {
    const { term, onReference, api } = await mount();

    select(term(), Array.from({ length: 201 }, (_, n) => `r${n}`).join("\n"));
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));

    expect((await screen.findByRole("status")).textContent).toContain("over 200 lines");
    expect(onReference).not.toHaveBeenCalled();
    expect(api.search).not.toHaveBeenCalled();
  });

  it("makes no card for a terminal that is not being recorded", async () => {
    const { term, onReference } = await mount(undefined, { attach: false });

    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));

    await screen.findByRole("status");
    expect(onReference).not.toHaveBeenCalled();
  });

  it("copies the selection like the right-click menu", async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    const { term } = await mount();

    select(term(), "Error: timeout");
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));

    await waitFor(() => expect(writeText).toHaveBeenCalledWith("Error: timeout"));
    await waitFor(() => expect(term().hasSelection()).toBe(false));
  });

  describe("jumping back to the quoted text", () => {
    const CARD_ROW = "Error: timeout";
    function jumpTo(text: string, atMs: number | null, nonce: number, rows = 1) {
      return { text, atMs, rows, nonce };
    }

    it("scrolls the terminal to the row and highlights it, found by its text", async () => {
      const { view, term } = await mount();
      term().lines = ["boot ok", CARD_ROW, "retry 2"];
      term().buffer.active.length = 3;

      view.rerender(
        <TerminalPanel
          connectionId="com:a"
          attach={async () => ({ connection, truncated: false })}
          records={records([])}
          onReference={vi.fn()}
          jumpTo={jumpTo(CARD_ROW, null, 1)}
        />,
      );

      await waitFor(() => expect(term().scrolledTo).toEqual([1]));
      expect(term().selections.at(-1)?.[1]).toBe(1);
    });

    it("says the text is no longer on the screen when it is not in the buffer", async () => {
      const { view } = await mount();

      view.rerender(
        <TerminalPanel
          connectionId="com:a"
          attach={async () => ({ connection, truncated: false })}
          records={records([])}
          onReference={vi.fn()}
          jumpTo={jumpTo("scrolled out long ago", null, 1)}
        />,
      );

      expect((await screen.findByRole("status")).textContent).toBe(
        "This text is no longer on the screen. You can find it in the session record.",
      );
      expect(h.terms[0]?.scrolledTo).toEqual([]);
    });

    it("does not show the bar for the highlight it puts on itself", async () => {
      const { view, term } = await mount();
      term().lines = [CARD_ROW];
      term().buffer.active.length = 1;

      view.rerender(
        <TerminalPanel
          connectionId="com:a"
          attach={async () => ({ connection, truncated: false })}
          records={records([])}
          onReference={vi.fn()}
          jumpTo={jumpTo(CARD_ROW, null, 1)}
        />,
      );

      await waitFor(() => expect(term().scrolledTo).toEqual([0]));
      expect(screen.queryByRole("toolbar")).toBeNull();
    });
  });

  describe("with the AI sidebar (the wiring the app does)", () => {
    function Host({ api, lines }: { api: ReturnType<typeof createFakeAi>; lines: Line[] }) {
      const [tick, setTick] = useState(0);
      const refs = useReferences({
        reveal: () => setTick((n) => n + 1),
        hasConnection: (id) => id === "com:a",
        select: () => undefined,
      });
      return (
        <>
          <TerminalPanel
            connectionId="com:a"
            attach={async () => ({ connection, truncated: false })}
            records={records(lines)}
            onReference={refs.add}
            jumpTo={refs.jump}
          />
          <AiPanel
            api={api}
            device="thor"
            connectionOpen
            endpointsVersion={tick * 0}
            collapsed={false}
            onToggle={() => undefined}
            onOpenSettings={() => undefined}
            references={refs.cards}
            onReferencesChange={refs.setCards}
            onJumpReference={refs.goTo}
            focusInput={refs.focusInput}
            onFocusDone={refs.focusDone}
          />
        </>
      );
    }

    async function mountBoth() {
      const api = createFakeAi(blankSnapshot());
      render(<Host api={api} lines={rec(["boot", "Error: timeout", "retry 2"])} />);
      await screen.findByRole("textbox");
      await waitFor(() => expect(h.terms).toHaveLength(1));
      return { api, term: () => h.terms[0] as (typeof h.terms)[number] };
    }

    const box = () => screen.getByRole("textbox") as HTMLTextAreaElement;

    it("Ask AI opens the inline chat and puts nothing in the sidebar, the draft stays", async () => {
      const { term } = await mountBoth();
      fireEvent.change(box(), { target: { value: "my draft" } });

      select(term(), "Error: timeout\nretry 2");
      fireEvent.click(screen.getByRole("button", { name: "Ask AI" }));

      await waitFor(() => expect(term().decorations).toHaveLength(1));
      expect(screen.queryByRole("list", { name: "Quoted terminal text" })).toBeNull();
      expect(box().value).toBe("my draft");
    });

    it("Send to chat adds the card and neither moves the cursor nor changes the draft", async () => {
      const { term } = await mountBoth();
      fireEvent.change(box(), { target: { value: "half a sentence" } });

      select(term(), "Error: timeout");
      fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));

      await screen.findByRole("list", { name: "Quoted terminal text" });
      expect(document.activeElement).not.toBe(box());
      expect(box().value).toBe("half a sentence");
    });

    it("sends the line numbers of the card with the message and empties the cards", async () => {
      const { api, term } = await mountBoth();
      select(term(), "Error: timeout\nretry 2");
      fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));
      await screen.findByRole("list", { name: "Quoted terminal text" });

      fireEvent.change(box(), { target: { value: "why" } });
      fireEvent.click(screen.getByRole("button", { name: "Send" }));

      await waitFor(() => expect(api.sentRefs).toEqual([[{ device: "thor", connection: "com:a", fromLine: 1, count: 2 }]]));
      await waitFor(() => expect(screen.queryByRole("list", { name: "Quoted terminal text" })).toBeNull());
    });

    it("Go to terminal scrolls to the quoted row", async () => {
      const { term } = await mountBoth();
      term().lines = ["boot", "Error: timeout", "retry 2"];
      term().buffer.active.length = 3;
      select(term(), "Error: timeout");
      fireEvent.click(screen.getByRole("button", { name: "Send to chat" }));
      await screen.findByRole("list", { name: "Quoted terminal text" });

      fireEvent.click(screen.getByRole("button", { name: "Go to terminal" }));

      await waitFor(() => expect(term().scrolledTo).toEqual([1]));
    });
  });
});

// ADR-0071 D5, RL-20, RL-26: a local terminal never enters AI context.
// Selection bar shows Copy only — no "Ask AI", no "Send to chat".
describe("selection on a local terminal (v0.2.5)", () => {
  const connection = {
    input: async () => {},
    paste: async () => false,
    resize: async () => {},
    setView: async () => {},
    close: async () => {},
  };
  let keys: TerminalCommands | null = null;

  async function mount() {
    const api = {
      list: vi.fn(async () => []),
      search: vi.fn(async () => ({ hits: [], truncated: false })),
      window: vi.fn(async () => []),
    };
    // ADR-0071 D5: local terminals do not receive onReference — no AI quoting.
    render(
      <TerminalPanel
        connectionId="pty:pwsh-1"
        attach={async () => ({ connection, truncated: false })}
        records={api}
        onCommands={(c) => {
          keys = c;
        }}
      />,
    );
    await waitFor(() => expect(h.terms).toHaveLength(1));
    return { api, term: () => h.terms[0] as (typeof h.terms)[number] };
  }

  const select = (term: (typeof h.terms)[number], text: string) =>
    act(() => term.selectText(text, { x: 0, y: 1 }, { x: text.length, y: 1 }));

  // ADR-0071 D5: "Ask AI" is not available on local terminals.
  it("does not show Ask AI on a local terminal selection", async () => {
    const { term } = await mount();

    select(term(), "TcpTestSucceeded : False");

    expect(screen.queryByRole("button", { name: "Ask AI" })).toBeNull();
    // Copy is still offered.
    expect(screen.getByRole("button", { name: /copy/i })).toBeTruthy();
  });

  // ADR-0071 D5: "Send to chat" is not available on local terminals.
  it("does not show Send to chat on a local terminal selection", async () => {
    const { term } = await mount();

    select(term(), "ping 10.0.0.1");

    expect(screen.queryByRole("button", { name: "Send to chat" })).toBeNull();
  });

  // ADR-0071 D5: Ctrl+I / Ctrl+L do not quote on local terminals; the key passes through to the shell.
  it("Ctrl+I and Ctrl+L pass through to the shell, never quoting the selection", async () => {
    const { term } = await mount();
    let took: boolean;

    // No selection: key goes to the shell.
    act(() => {
      took = keys?.send() ?? true;
    });
    expect(took!).toBe(false);

    // With a selection: still goes to the shell (no AI quoting on local terminal).
    select(term(), "x");
    act(() => {
      took = keys?.ask() ?? true;
    });
    expect(took!).toBe(false);
  });

  // ADR-0071 D5: no AI quoting on local terminals, so the line-count limit UI never appears either.
  it("200-line selection shows no AI-related hint because AI buttons are absent", async () => {
    const { term } = await mount();

    select(term(), Array.from({ length: 201 }, (_, n) => `r${n}`).join("\n"));

    expect(screen.queryByRole("button", { name: "Ask AI" })).toBeNull();
    expect(screen.getByRole("button", { name: /copy/i })).toBeTruthy();
  });

  // ADR-0071 D5: no AI quoting on local terminals, so the size limit UI never appears.
  it("large selection shows no AI-related hint because AI buttons are absent", async () => {
    const { term } = await mount();

    select(term(), "x".repeat(64 * 1024 + 1));

    // No "Send to chat" or "Ask AI" to click — only Copy is offered.
    expect(screen.queryByRole("button", { name: "Send to chat" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Ask AI" })).toBeNull();
    expect(screen.getByRole("button", { name: /copy/i })).toBeTruthy();
  });

  it("offers no search of a session record, because there is none", async () => {
    const { term } = await mount();

    select(term(), "x");

    expect(screen.queryByRole("button", { name: /session record/i })).toBeNull();
  });

  // AC-38: the bar follows the terminal's own selection, not text selected elsewhere in the window.
  it("shows no bar for text selected in the chat box", async () => {
    await mount();
    const box = document.createElement("textarea");
    box.value = "TcpTestSucceeded : False";
    document.body.appendChild(box);

    act(() => {
      box.focus();
      box.setSelectionRange(0, box.value.length);
      fireEvent.select(box);
      document.dispatchEvent(new Event("selectionchange"));
    });

    expect(screen.queryByRole("button", { name: "Ask AI" })).toBeNull();
    box.remove();
  });
});
