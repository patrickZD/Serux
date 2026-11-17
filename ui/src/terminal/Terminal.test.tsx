import { render, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";


import { TerminalView } from "./Terminal";

// jsdom has no canvas or layout engine, so the xterm instance is replaced by a
// recording fake. These tests check the component's lifecycle, not xterm itself.
// vi.mock is hoisted above the file's top-level code, so the fakes and the
// shared `instances` array are defined via vi.hoisted.
const { instances, FakeTerminal, FakeFitAddon } = vi.hoisted(() => {
  const list: Array<{
    opened: HTMLElement | null;
    disposed: boolean;
    focused: boolean;
    loaded: unknown[];
    options: { theme?: unknown };
  }> = [];

  class FakeTerminalCtor {
    opened: HTMLElement | null = null;
    disposed = false;
    focused = false;
    loaded: unknown[] = [];
    options: { theme?: unknown };

    constructor(options: { theme?: unknown } = {}) {
      this.options = { ...options };
      list.push(this);
    }

    open(el: HTMLElement): void {
      this.opened = el;
    }

    focus(): void {
      this.focused = true;
    }

    loadAddon(addon: unknown): void {
      this.loaded.push(addon);
    }

    dispose(): void {
      this.disposed = true;
    }
  }

  class FakeFitAddonCtor {
    fit(): void {}
  }

  return { instances: list, FakeTerminal: FakeTerminalCtor, FakeFitAddon: FakeFitAddonCtor };
});

vi.mock("@xterm/xterm", () => ({ Terminal: FakeTerminal }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: FakeFitAddon }));
vi.mock("@xterm/xterm/css/xterm.css", () => ({}));

afterEach(() => {
  instances.length = 0;
});

describe("TerminalView", () => {
  it("opens one xterm instance on the rendered container", () => {
    const { container } = render(<TerminalView />);

    expect(instances).toHaveLength(1);
    expect(instances[0]?.opened).toBe(container.querySelector("[data-testid='terminal']"));
  });

  it("loads the fit addon so the terminal follows its container size", () => {
    render(<TerminalView />);

    expect(instances[0]?.loaded).toHaveLength(1);
    expect(instances[0]?.loaded[0]).toBeInstanceOf(FakeFitAddon);
  });

  it("focuses the terminal on mount so typing works without a first click", () => {
    // Prove-It: the live window showed no cursor because nothing focused xterm.
    render(<TerminalView />);

    expect(instances[0]?.focused).toBe(true);
  });

  it("starts with the colors read from the theme tokens", () => {
    render(<TerminalView />);

    expect(instances[0]?.options.theme).toBeDefined();
  });

  it("applies a fresh theme when data-theme changes", async () => {
    // Switching between dark and light must repaint the terminal (ADR-0019).
    render(<TerminalView />);
    const first = instances[0]?.options.theme;

    document.documentElement.setAttribute("data-theme", "light");

    await waitFor(() => expect(instances[0]?.options.theme).not.toBe(first));
  });

  it("stops watching the theme after unmount", async () => {
    const { unmount } = render(<TerminalView />);
    unmount();
    const afterUnmount = instances[0]?.options.theme;

    document.documentElement.setAttribute("data-theme", "dark");
    await new Promise((resolve) => setTimeout(resolve, 20));

    expect(instances[0]?.options.theme).toBe(afterUnmount);
  });

  it("disposes the xterm instance when the component unmounts", () => {
    const { unmount } = render(<TerminalView />);
    expect(instances[0]?.disposed).toBe(false);

    unmount();

    expect(instances[0]?.disposed).toBe(true);
  });

  it("does not keep terminal bytes in React state", () => {
    // RL-15 / ADR-0013: the component renders a bare container and holds no
    // output text of its own, so there is nothing for React to re-render.
    const { container } = render(<TerminalView />);

    expect(container.textContent).toBe("");
  });
});
