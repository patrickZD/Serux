import { act, cleanup, render, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TerminalPanel } from "../terminal/TerminalPanel";

// AC-148, RL-20, ADR-0049 (T107), window side: what a local terminal prints goes
// to xterm and nowhere else. It is not in React state or props, in the page
// markup, in the storages or in the log. The backend side is `local_shell_e2e`.

const CANARY = "LOCAL-CANARY-t107-9d41c7";

const h = vi.hoisted(() => {
  const terms: Array<{ written: string[] }> = [];
  const conns: Array<{ id: string; sink: (b: Uint8Array, at: number) => void }> = [];

  class FakeTerminalCtor {
    written: string[] = [];
    rows = 24;
    cols = 80;
    options: Record<string, unknown>;
    element: HTMLElement | undefined;
    buffer = {
      active: {
        length: 0,
        baseY: 0,
        cursorY: 0,
        viewportY: 0,
        type: "normal",
        getLine: () => undefined,
      },
    };

    constructor(options: Record<string, unknown> = {}) {
      this.options = { ...options };
      terms.push(this);
    }

    open(el: HTMLElement): void {
      this.element = el;
    }
    loadAddon(): void {}
    focus(): void {}
    dispose(): void {}
    clear(): void {}
    clearSelection(): void {}
    hasSelection(): boolean {
      return false;
    }
    getSelection(): string {
      return "";
    }
    getSelectionPosition(): undefined {
      return undefined;
    }
    select(): void {}
    selectAll(): void {}
    paste(): void {}
    scrollToLine(): void {}
    attachCustomKeyEventHandler(): void {}
    registerMarker() {
      return { line: 0, isDisposed: false, dispose() {}, onDispose: () => ({ dispose() {} }) };
    }
    registerDecoration(): undefined {
      return undefined;
    }
    onWriteParsed() {
      return { dispose() {} };
    }
    write(data: Uint8Array | string, done?: () => void): void {
      this.written.push(typeof data === "string" ? data : new TextDecoder().decode(data));
      done?.();
    }
    onData() {
      return { dispose() {} };
    }
    onResize() {
      return { dispose() {} };
    }
    onScroll() {
      return { dispose() {} };
    }
    onSelectionChange() {
      return { dispose() {} };
    }
  }

  class FakeFitAddonCtor {
    fit(): void {}
  }

  const openTerminal = vi.fn(async (id: string, sink: (b: Uint8Array, at: number) => void) => {
    conns.push({ id, sink });
    return {
      input: async () => {},
      paste: async () => false,
      resize: async () => {},
      setView: async () => {},
      close: async () => {},
    };
  });

  return { terms, conns, openTerminal, FakeTerminalCtor, FakeFitAddonCtor };
});

vi.mock("@xterm/xterm", () => ({ Terminal: h.FakeTerminalCtor }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: h.FakeFitAddonCtor }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));
vi.mock("../terminal/channel", () => ({ openTerminal: h.openTerminal }));

const logged: string[] = [];

beforeEach(async () => {
  localStorage.clear();
  sessionStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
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
  h.terms.length = 0;
  h.conns.length = 0;
  h.openTerminal.mockClear();
});

/** Every spelling a string could take in text. */
function spellings(): string[] {
  const hex = [...new TextEncoder().encode(CANARY)].map((b) => b.toString(16).padStart(2, "0")).join("");
  return [CANARY, CANARY.toLowerCase(), btoa(CANARY), hex, hex.toUpperCase(), encodeURIComponent(CANARY)];
}

const hits = (text: string) => spellings().filter((s) => text.includes(s));

/**
 * JSON for a value that may hold cycles, DOM nodes and functions. A `useRef`
 * cell is not state, and it is where the xterm instance lives, so a value shaped
 * like `{ current }` is left out wherever it sits, for instance in an effect's
 * dependency list. So are React's own back links on an element.
 */
function plain(value: unknown): string {
  const seen = new WeakSet<object>();
  return JSON.stringify(value, (key, v: unknown) => {
    if (typeof v === "function" || v instanceof Node || key === "_owner" || key === "_store") {
      return undefined;
    }
    if (typeof v === "object" && v !== null) {
      if (!Array.isArray(v) && Object.keys(v).join() === "current") {
        return undefined;
      }
      if (seen.has(v)) {
        return undefined;
      }
      seen.add(v);
    }
    return v;
  });
}

interface Fiber {
  child: Fiber | null;
  sibling: Fiber | null;
  memoizedProps: unknown;
  memoizedState: unknown;
  stateNode: { current?: Fiber } | null;
}

/**
 * The state and props of every component under `container`, as text. Hook
 * state is read from the fibers.
 */
function reactHeld(container: HTMLElement): string {
  const key = Object.keys(container).find((k) => k.startsWith("__reactContainer$"));
  // The key holds the first root fiber. React swaps it for a copy on every
  // commit, so the live tree hangs off the fiber root's `current`.
  const first = (container as unknown as Record<string, Fiber | null>)[key as string];
  if (first === null || first === undefined) {
    return "";
  }
  const root = first.stateNode?.current ?? first;
  const parts: string[] = [];
  const visit = (fiber: Fiber | null): void => {
    for (let f = fiber; f !== null; f = f.sibling) {
      parts.push(plain(f.memoizedProps));
      let hook = f.memoizedState as { memoizedState: unknown; next: unknown } | null;
      while (hook !== null && typeof hook === "object" && "next" in hook) {
        const cell = hook.memoizedState;
        parts.push(plain(cell));
        hook = hook.next as typeof hook;
      }
      visit(f.child);
    }
  };
  visit(root);
  return parts.join("\n");
}

function everythingTheWindowHolds(container: HTMLElement): string {
  const fields = [...document.querySelectorAll("input, textarea")].map((el) => (el as HTMLInputElement).value);
  const stores = [localStorage, sessionStorage].map((s) =>
    JSON.stringify(Object.fromEntries(Object.keys(s).map((k) => [k, s.getItem(k)]))),
  );
  return JSON.stringify({ html: document.documentElement.outerHTML, fields, stores, logged, react: reactHeld(container) });
}

describe("local terminal output in the window (AC-148, RL-20)", () => {
  it("sees text a component keeps in state or props, so the scan above can fail", () => {
    function Keeper({ shown }: { shown: string }) {
      const [kept] = useState(CANARY);
      return <p>{kept.length + shown.length}</p>;
    }
    const { container } = render(<Keeper shown={CANARY} />);

    const held = reactHeld(container);
    expect(held.split(CANARY).length - 1).toBeGreaterThanOrEqual(2);
  });

  async function mountAndPrint(chunks: number) {
    const { container } = render(<TerminalPanel connectionId="pty:local-test-1" localLabel="Local pwsh" />);
    await waitFor(() => expect(h.conns).toHaveLength(1));
    const bytes = new TextEncoder().encode(`PS C:\\> echo ${CANARY}\r\n${CANARY}\r\n`);
    for (let i = 0; i < chunks; i += 1) {
      act(() => h.conns[0]?.sink(bytes, 1000 + i));
    }
    return container;
  }

  it("is found where it belongs, so a zero count elsewhere means something", async () => {
    await mountAndPrint(1);

    expect(h.terms[0]?.written.join("")).toContain(CANARY);
    expect(hits(plain({ written: h.terms[0]?.written }))).not.toHaveLength(0);
  });

  it("is in no state, props, markup, storage or log of the window while it prints", async () => {
    const container = await mountAndPrint(200);

    expect(h.terms[0]?.written.length).toBeGreaterThanOrEqual(200);
    expect(hits(everythingTheWindowHolds(container))).toEqual([]);
  });

  it("is in no state, props, markup, storage or log of the window after the terminal is closed", async () => {
    const container = await mountAndPrint(20);

    cleanup();

    expect(hits(everythingTheWindowHolds(container))).toEqual([]);
  });
});
