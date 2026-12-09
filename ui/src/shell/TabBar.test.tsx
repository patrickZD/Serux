import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import { initI18n } from "../i18n";
import type { SessionView } from "./api";
import { StatusDot } from "./StatusDot";
import { TabBar, type AiMark, type AiMarks } from "./TabBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const tab = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

describe("StatusDot (DESIGN.md 3.1.2)", () => {
  it.each([
    ["connected", "Connected", "--srx-risk-r0"],
    ["connecting", "Connecting", "--srx-accent-primary"],
    ["reconnecting", "Reconnecting", "--srx-risk-r2"],
    ["error", "Error", "--srx-risk-r3"],
    ["disconnected", "Disconnected", "--srx-fg-muted"],
  ] as const)("shows %s as %s in %s", (status, label, variable) => {
    render(<StatusDot status={status} />);

    const dot = screen.getByLabelText(label);
    expect(dot.getAttribute("data-status")).toBe(status);
    expect(dot.className).toContain(`srx-dot--${status}`);
    expect(variable.startsWith("--srx-")).toBe(true);
  });

  it("can be told apart without color: every status has its own name for a screen reader", () => {
    const names = (["connected", "connecting", "reconnecting", "error", "disconnected"] as const).map(
      (s) => {
        const { unmount } = render(<StatusDot status={s} />);
        const label = document.querySelector("[data-status]")?.getAttribute("aria-label");
        unmount();
        return label;
      },
    );

    expect(new Set(names).size).toBe(5);
    expect(names.every((n) => n !== null && n !== "")).toBe(true);
  });

  it("uses only theme variables for its colors, never a fixed value (RL-19)", () => {
    // Read the file itself: a CSS import is processed away under test and would
    // hand back nothing to check.
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    // Only the rules that paint a dot: the reduced-motion rule for the reconnecting
    // dot also names a state but sets no color.
    const dotRules = css
      .split("}")
      .filter((r) => /\.srx-dot--\w+\s*\{/.test(r) && r.includes("background"));

    expect(dotRules.length).toBe(5);
    for (const rule of dotRules) {
      expect(rule).toMatch(/background:\s*var\(--srx-/);
      expect(rule).not.toMatch(/#[0-9a-fA-F]{3,8}|rgb\(|hsl\(/);
    }
  });

  it("maps the five states to the five variables DESIGN.md 3.1.2 names", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const want: Record<string, string> = {
      connected: "--srx-risk-r0",
      connecting: "--srx-accent-primary",
      reconnecting: "--srx-risk-r2",
      error: "--srx-risk-r3",
      disconnected: "--srx-fg-muted",
    };

    for (const [status, variable] of Object.entries(want)) {
      const rule =
        css
          .split("}")
          .find((r) => r.includes(`.srx-dot--${status} {`) && r.includes("background")) ?? "";
      expect(rule, status).toContain(`var(${variable})`);
    }
  });
});

describe("TabBar", () => {
  const setup = (tabs: SessionView[], selected: string | null, extra: { onMove?: Mock } = {}) => {
    const props = {
      tabs,
      selected,
      onSelect: vi.fn(),
      onClose: vi.fn(),
      onNew: vi.fn(),
      onMove: undefined as Mock | undefined,
      ...extra,
    };
    render(<TabBar {...props} />);
    return props;
  };

  it("puts the port in the tooltip of a serial tab only", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", target: "u@h:22" })], "com:n60-com");

    expect(screen.getByRole("tab", { name: /n60-com/ }).getAttribute("title")).toBe("n60-com · COM5");
    expect(screen.getByRole("tab", { name: /n60-ssh/ }).getAttribute("title")).toBeNull();
  });

  it("shows each connection by the name the person gave it", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], "com:n60-com");

    expect(screen.getByRole("tab", { name: /n60-com/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /n60-ssh/ })).toBeTruthy();
  });

  it("marks the selected tab for assistive technology and the others not", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], "ssh:n60-ssh");

    expect(screen.getByRole("tab", { name: /n60-ssh/ }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByRole("tab", { name: /n60-com/ }).getAttribute("aria-selected")).toBe("false");
  });

  it("labels the kind of connection, COM or SSH", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], null);

    expect(screen.getByText("COM")).toBeTruthy();
    expect(screen.getByText("SSH")).toBeTruthy();
  });

  it("marks the kind of each tab with an icon, and keeps the word for screen readers (DESIGN.md 3.1.14)", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], null);

    const icons = screen.getAllByRole("tab").map((x) => x.querySelector("[data-icon]")?.getAttribute("data-icon"));
    expect(icons).toEqual(["serial", "ssh"]);
    expect(screen.getByText("COM").className).toBe("srx-vh");
  });

  it("draws a local terminal with its own icon and says Local to screen readers (ADR-0049)", () => {
    setup(
      [tab(), tab({ connectionId: "pty:local-pwsh-1", deviceId: undefined, kind: "local", name: "Local pwsh" })],
      null,
    );

    // Figure 5: square-terminal, told apart from SSH by the local color on the whole tab.
    const icons = screen.getAllByRole("tab").map((x) => x.querySelector("[data-icon]")?.getAttribute("data-icon"));
    expect(icons).toEqual(["serial", "localTab"]);
    const tabs = screen.getAllByRole("tab").map((x) => x.parentElement?.className);
    expect(tabs).toEqual(["srx-tab", "srx-tab srx-tab--local"]);
    expect(screen.getByText("Local").className).toBe("srx-vh");
    expect(screen.getByRole("button", { name: "Close Local pwsh" })).toBeTruthy();
  });

  it("shows each tab's own status dot", () => {
    setup(
      [tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh", status: "disconnected" })],
      null,
    );

    expect(screen.getByLabelText("Connected")).toBeTruthy();
    expect(screen.getByLabelText("Disconnected")).toBeTruthy();
  });

  it("selects a tab when it is clicked", () => {
    const p = setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], "com:n60-com");

    fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));

    expect(p.onSelect).toHaveBeenCalledWith("ssh:n60-ssh");
  });

  it("closes a tab from its own close button, without selecting it first", () => {
    const p = setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], "com:n60-com");

    fireEvent.click(screen.getByRole("button", { name: "Close n60-ssh" }));

    expect(p.onClose).toHaveBeenCalledWith("ssh:n60-ssh");
    expect(p.onSelect).not.toHaveBeenCalled();
  });

  it("has a new-session button beside the tabs", () => {
    const p = setup([tab()], null);

    fireEvent.click(screen.getByRole("button", { name: "New session" }));

    expect(p.onNew).toHaveBeenCalledTimes(1);
  });

  it("hands the plus button itself to onNew, so the type dialog can give the focus back to it", () => {
    const p = setup([tab()], null);
    const plus = screen.getByRole("button", { name: "New session" });

    fireEvent.click(plus);

    expect(p.onNew).toHaveBeenCalledWith(plus);
    expect(plus.getAttribute("aria-haspopup")).toBe("dialog");
  });

  it("draws nothing when there is no tab, so no lone + is left behind", () => {
    setup([], null);

    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.queryByRole("button", { name: "New session" })).toBeNull();
  });

  it("puts the close button inside the drawn tab, beside the tab itself, not in it", () => {
    setup([tab()], null);

    const closeButton = screen.getByRole("button", { name: /Close/ });
    const theTab = screen.getByRole("tab");
    expect(closeButton.parentElement).toBe(theTab.parentElement);
    expect(theTab.contains(closeButton)).toBe(false);
  });

  it("moves between tabs with the arrow keys, as a tab list does", () => {
    const p = setup(
      [tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })],
      "com:n60-com",
    );

    fireEvent.keyDown(screen.getByRole("tab", { name: /n60-com/ }), { key: "ArrowRight" });

    expect(p.onSelect).toHaveBeenCalledWith("ssh:n60-ssh");
  });

  it("wraps from the last tab to the first on ArrowRight", () => {
    const p = setup(
      [tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })],
      "ssh:n60-ssh",
    );

    fireEvent.keyDown(screen.getByRole("tab", { name: /n60-ssh/ }), { key: "ArrowRight" });

    expect(p.onSelect).toHaveBeenCalledWith("com:n60-com");
  });

  describe("moving a tab (DESIGN.md 3.1.19)", () => {
    const three = () => [
      tab(),
      tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" }),
      tab({ connectionId: "pty:local-pwsh-1", deviceId: undefined, kind: "local", name: "Local pwsh" }),
    ];
    /** jsdom lays nothing out: give tab i the box [i*100, i*100+100). */
    const layOut = () => {
      document.querySelectorAll<HTMLElement>(".srx-tab").forEach((el, i) => {
        el.getBoundingClientRect = () =>
          ({ left: i * 100, right: i * 100 + 100, width: 100, top: 0, bottom: 30, height: 30, x: i * 100, y: 0 }) as DOMRect;
      });
    };
    const drag = (name: RegExp, fromX: number, toX: number) => {
      const el = screen.getByRole("tab", { name });
      fireEvent.pointerDown(el, { button: 0, clientX: fromX, pointerId: 1 });
      fireEvent.pointerMove(el, { clientX: (fromX + toX) / 2, pointerId: 1 });
      fireEvent.pointerMove(el, { clientX: toX, pointerId: 1 });
      fireEvent.pointerUp(el, { clientX: toX, pointerId: 1 });
    };

    it("drops a dragged tab where the pointer lets go", () => {
      const p = setup(three(), "com:n60-com", { onMove: vi.fn() });
      layOut();

      drag(/Local pwsh/, 250, 20);

      expect(p.onMove).toHaveBeenCalledWith("pty:local-pwsh-1", 0);
    });

    it("moves to the right past the middle of the next tab, not before", () => {
      const p = setup(three(), "com:n60-com", { onMove: vi.fn() });
      layOut();

      drag(/n60-com/, 50, 140);
      expect(p.onMove).not.toHaveBeenCalled();

      drag(/n60-com/, 50, 160);
      expect(p.onMove).toHaveBeenCalledWith("com:n60-com", 1);
    });

    it("treats a small wobble as a click: it selects and does not move", () => {
      const p = setup(three(), "com:n60-com", { onMove: vi.fn() });
      layOut();

      drag(/n60-ssh/, 150, 152);
      fireEvent.click(screen.getByRole("tab", { name: /n60-ssh/ }));

      expect(p.onMove).not.toHaveBeenCalled();
      expect(p.onSelect).toHaveBeenCalledWith("ssh:n60-ssh");
    });

    it("does not select the tab when a drag ends on it", () => {
      const p = setup(three(), "com:n60-com", { onMove: vi.fn() });
      layOut();

      drag(/Local pwsh/, 250, 20);
      fireEvent.click(screen.getByRole("tab", { name: /Local pwsh/ }));

      expect(p.onSelect).not.toHaveBeenCalled();
    });

    it("moves the focused tab with Ctrl+Shift+Left and Right, stopping at the ends", () => {
      const p = setup(three(), "ssh:n60-ssh", { onMove: vi.fn() });

      fireEvent.keyDown(screen.getByRole("tab", { name: /n60-ssh/ }), { key: "ArrowLeft", ctrlKey: true, shiftKey: true });
      expect(p.onMove).toHaveBeenLastCalledWith("ssh:n60-ssh", 0);
      fireEvent.keyDown(screen.getByRole("tab", { name: /n60-ssh/ }), { key: "ArrowRight", ctrlKey: true, shiftKey: true });
      expect(p.onMove).toHaveBeenLastCalledWith("ssh:n60-ssh", 2);
      expect(p.onSelect).not.toHaveBeenCalled();

      p.onMove?.mockClear();
      fireEvent.keyDown(screen.getByRole("tab", { name: /n60-com/ }), { key: "ArrowLeft", ctrlKey: true, shiftKey: true });
      expect(p.onMove).not.toHaveBeenCalled();
    });

    it("does not offer to move when there is nothing to move it with", () => {
      const p = setup(three(), "com:n60-com");
      layOut();

      drag(/Local pwsh/, 250, 20);
      fireEvent.click(screen.getByRole("tab", { name: /Local pwsh/ }));

      expect(p.onSelect).toHaveBeenCalledWith("pty:local-pwsh-1");
    });
  });

  it("shows a name as text, never as markup (RL-15)", () => {
    const evil = '<img src=x onerror="alert(1)">';
    const { container } = render(
      <TabBar
        tabs={[tab({ name: evil })]}
        selected={null}
        onSelect={vi.fn()}
        onClose={vi.fn()}
        onNew={vi.fn()}
      />,
    );

    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain(evil);
  });

  it("names the close button after the connection, so each one is told apart", () => {
    setup([tab(), tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" })], null);

    expect(screen.getByRole("button", { name: "Close n60-com" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Close n60-ssh" })).toBeTruthy();
  });
});

/** Marks the test changes by hand, told to the tabs as the store tells them. */
function handMarks(initial: Record<string, AiMark>) {
  const now: Record<string, AiMark> = { ...initial };
  const listeners = new Set<() => void>();
  const marks: AiMarks = {
    subscribe: (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    markOf: (id) => now[id] ?? null,
  };
  const set = (id: string, mark: AiMark) => {
    now[id] = mark;
    act(() => listeners.forEach((l) => l()));
  };
  return { marks, set };
}

const com = tab();
const ssh = tab({ connectionId: "ssh:n60-ssh", kind: "ssh", name: "n60-ssh" });
const dotOf = (name: RegExp) => screen.getByRole("tab", { name }).querySelector(".srx-tab__ai");

// ADR-0062 B7, DESIGN.md 3.6 "窗口里的行为": a tab says when its AI conversation runs or waits.
describe("the AI dot of a tab", () => {
  const draw = (marks: AiMarks, selected = com.connectionId) =>
    render(
      <TabBar tabs={[com, ssh]} selected={selected} aiMarks={marks} onSelect={vi.fn()} onClose={vi.fn()} onNew={vi.fn()} />,
    );

  it("comes after the name, hidden from readers, and the tab's name says the state; the selected tab has one too", () => {
    draw(handMarks({ [com.connectionId]: "running", [ssh.connectionId]: "waiting" }).marks);

    const running = dotOf(/n60-com/);
    expect(running?.getAttribute("data-state")).toBe("running");
    expect(running?.getAttribute("aria-hidden")).toBe("true");
    expect(running?.previousElementSibling?.className).toContain("srx-tab__name");
    expect(dotOf(/n60-ssh/)?.getAttribute("data-state")).toBe("waiting");
    expect(screen.getByRole("tab", { name: /n60-com.*Running/ })).toBeTruthy();
    expect(screen.getByRole("tab", { name: /n60-ssh.*Waiting for you/ })).toBeTruthy();
  });

  it("is not drawn while the conversation neither runs nor waits, and follows a change", () => {
    const hand = handMarks({});
    draw(hand.marks);
    expect(dotOf(/n60-ssh/)).toBeNull();

    hand.set(ssh.connectionId, "waiting");
    expect(dotOf(/n60-ssh/)?.getAttribute("data-state")).toBe("waiting");

    hand.set(ssh.connectionId, null);
    expect(dotOf(/n60-ssh/)).toBeNull();
    expect(screen.getByRole("tab", { name: /n60-ssh/ }).textContent).not.toContain("Waiting");
  });

  it("pulses in the accent colour while running, takes R1's colour while waiting, and keeps still for reduced motion", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8").replace(/\r\n/g, "\n");
    /** The last top-level rule whose selector line is exactly `selector`. */
    const ruleOf = (selector: string) => {
      const all = css.split("}").filter((r) => r.includes(`\n${selector} {`));
      return all[all.length - 1] ?? "";
    };
    const dot = ruleOf(".srx-tab__ai");
    expect(dot).toMatch(/width:\s*6px/);
    expect(dot).toMatch(/height:\s*6px/);
    expect(dot).toMatch(/border-radius:\s*50%/);
    const running = ruleOf('.srx-tab__ai[data-state="running"]');
    expect(running).toContain("background: var(--srx-accent-primary)");
    expect(running).toMatch(/animation:\s*srx-pulse 1\.4s ease-in-out infinite/);
    expect(ruleOf('.srx-tab__ai[data-state="waiting"]')).toContain("background: var(--srx-risk-r1)");
    expect(css).toMatch(
      /@media \(prefers-reduced-motion: reduce\) \{\s*\.srx-tab__ai\[data-state="running"\] \{\s*animation: none;/,
    );
  });
});
