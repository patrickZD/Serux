import { readFileSync } from "node:fs";
import { resolve } from "node:path";

import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { DeviceView, TagView } from "../device/api";
import { initI18n } from "../i18n";
import type { SessionView } from "./api";
import { DeviceBar, worstStatus } from "./DeviceBar";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const dev = (id: string, name: string, tags: string[] = []): DeviceView => ({
  id,
  name,
  modelNo: null,
  softwareVersion: null,
  tags,
});
const tag = (id: string, name: string): TagView => ({ id, name, color: "violet", devicesUsing: 1 });
const conn = (over: Partial<SessionView> = {}): SessionView => ({
  connectionId: "com:n60",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
  ...over,
});

const DEVICES = [dev("n60", "N60-A1D1", ["t1"]), dev("t80", "T80-A3D1"), dev("idle", "Idle board")];
const TAGS = [tag("t1", "Acme")];

const setup = (over: Partial<Parameters<typeof DeviceBar>[0]> = {}) => {
  const props = {
    devices: DEVICES,
    tags: TAGS,
    connections: [
      conn(),
      conn({ connectionId: "ssh:n60", kind: "ssh", name: "n60-ssh", status: "reconnecting" }),
      conn({ connectionId: "com:t80", deviceId: "t80", name: "t80-com", status: "error" }),
    ],
    selectedConnectionId: null as string | null,
    collapsed: false,
    onToggle: vi.fn(),
    onSelectConnection: vi.fn(),
    onNewForDevice: vi.fn(),
    onOpenLast: vi.fn(),
    ...over,
  };
  render(<DeviceBar {...props} />);
  return props;
};

const row = (name: string) => screen.getByRole("listitem", { name });

describe("worstStatus", () => {
  it("takes the worst state present, in the order error, reconnecting, connecting, disconnected, connected", () => {
    const order = ["connected", "disconnected", "connecting", "reconnecting", "error"] as const;
    for (let i = 1; i < order.length; i += 1) {
      expect(worstStatus([order[i - 1] as never, order[i] as never])).toBe(order[i]);
      expect(worstStatus([order[i] as never, order[i - 1] as never])).toBe(order[i]);
    }
  });

  it("is null when there is no connection", () => {
    expect(worstStatus([])).toBeNull();
  });
});

describe("DeviceBar list (DESIGN.md 3.1.6)", () => {
  it("lists every device, in the order of the catalog", () => {
    setup();

    const items = within(screen.getByRole("list", { name: "Device list" })).getAllByRole("listitem");

    expect(items.map((i) => i.getAttribute("aria-label"))).toEqual(["N60-A1D1", "T80-A3D1", "Idle board"]);
  });

  it("shows a device's customer tags as capsules", () => {
    setup();

    expect(within(row("N60-A1D1")).getByText("Acme")).toBeTruthy();
  });

  it("shows each open connection with its state and its type", () => {
    setup();

    const r = row("N60-A1D1");
    expect(within(r).getByRole("button", { name: /n60-com/ }).textContent).toContain("COM");
    expect(within(r).getByRole("button", { name: /n60-ssh/ }).textContent).toContain("SSH");
    expect(within(r).getByRole("img", { name: "Connected" })).toBeTruthy();
    expect(within(r).getByRole("img", { name: "Reconnecting" })).toBeTruthy();
  });

  it("names each connection and marks its type with an icon (DESIGN.md 3.1.14)", () => {
    setup();

    const r = row("N60-A1D1");
    const com = within(r).getByRole("button", { name: /n60-com/ });
    const ssh = within(r).getByRole("button", { name: /n60-ssh/ });
    expect(com.textContent).toContain("n60-com");
    expect(com.querySelector("[data-icon]")?.getAttribute("data-icon")).toBe("serial");
    expect(ssh.querySelector("[data-icon]")?.getAttribute("data-icon")).toBe("ssh");
  });

  it("says a device with no open connection is not connected", () => {
    setup();

    expect(within(row("Idle board")).getByText("Offline")).toBeTruthy();
    expect(within(row("N60-A1D1")).queryByText("Offline")).toBeNull();
  });

  it("says so when there are no devices", () => {
    setup({ devices: [], connections: [] });

    expect(screen.getByText("No devices yet")).toBeTruthy();
  });

  it("shows names and tags as text, never as markup (RL-15)", () => {
    setup({
      devices: [dev("x", "<img src=x onerror=alert(1)>", ["t2"])],
      tags: [tag("t2", "<b>t</b>")],
      connections: [],
    });

    expect(document.querySelector("img")).toBeNull();
    expect(document.querySelector("b")).toBeNull();
    expect(screen.getByText("<img src=x onerror=alert(1)>")).toBeTruthy();
  });

  it("marks the device of the selected tab, and no other", () => {
    setup({ selectedConnectionId: "ssh:n60" });

    expect(row("N60-A1D1").getAttribute("aria-current")).toBe("true");
    expect(row("T80-A3D1").getAttribute("aria-current")).toBeNull();
  });

  it("marks no device when no tab is selected", () => {
    setup({ selectedConnectionId: null });

    expect(document.querySelector("[aria-current]")).toBeNull();
  });

  it("does not mark a device for a selected tab that belongs to none", () => {
    setup({ selectedConnectionId: "com:stray" });

    expect(document.querySelector("[aria-current]")).toBeNull();
  });
});

describe("DeviceBar double-click (F-SER-11)", () => {
  afterEach(() => vi.useRealTimers());

  const doubleClick = (button: HTMLElement) => {
    fireEvent.click(button);
    fireEvent.click(button);
    fireEvent.doubleClick(button);
  };

  it("opens the last serial connection of a device that has none open, and not the dialog", () => {
    vi.useFakeTimers();
    const p = setup();

    doubleClick(within(row("Idle board")).getByRole("button", { name: "Idle board" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).toHaveBeenCalledTimes(1);
    expect(p.onOpenLast).toHaveBeenCalledWith("idle");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("does the same from the dot of the collapsed bar", () => {
    vi.useFakeTimers();
    const p = setup({ collapsed: true });

    doubleClick(screen.getByRole("button", { name: "Idle board" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).toHaveBeenCalledWith("idle");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("only selects the connection for a device that already has one open", () => {
    vi.useFakeTimers();
    const p = setup();

    doubleClick(within(row("N60-A1D1")).getByRole("button", { name: "N60-A1D1" }));
    vi.advanceTimersByTime(1000);

    expect(p.onOpenLast).not.toHaveBeenCalled();
    expect(p.onNewForDevice).not.toHaveBeenCalled();
    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60");
  });

  it("still opens the dialog on a single click, after the time a second click would take", () => {
    vi.useFakeTimers();
    const p = setup();

    fireEvent.click(within(row("Idle board")).getByRole("button", { name: "Idle board" }));
    expect(p.onNewForDevice).not.toHaveBeenCalled();
    vi.advanceTimersByTime(500);

    expect(p.onNewForDevice).toHaveBeenCalledWith("idle");
    expect(p.onOpenLast).not.toHaveBeenCalled();
  });
});

describe("DeviceBar clicks", () => {
  it("goes to the first open connection of a device when its row is clicked", () => {
    const p = setup();

    fireEvent.click(within(row("N60-A1D1")).getByRole("button", { name: "N60-A1D1" }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:n60");
    expect(p.onNewForDevice).not.toHaveBeenCalled();
  });

  it("starts a new serial session for a device that has no connection", async () => {
    const p = setup();

    fireEvent.click(within(row("Idle board")).getByRole("button", { name: "Idle board" }));

    await waitFor(() => expect(p.onNewForDevice).toHaveBeenCalledWith("idle"));
    expect(p.onSelectConnection).not.toHaveBeenCalled();
  });

  it("goes to the very connection that was clicked", () => {
    const p = setup();

    fireEvent.click(within(row("N60-A1D1")).getByRole("button", { name: /n60-ssh/ }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("ssh:n60");
  });

  it("can be reached and used with the keyboard", () => {
    setup();

    const buttons = within(row("N60-A1D1")).getAllByRole("button");

    for (const b of buttons) {
      expect((b as HTMLButtonElement).tabIndex).toBeGreaterThanOrEqual(0);
      expect(b.tagName).toBe("BUTTON");
    }
  });
});

describe("DeviceBar collapsed (ADR-0028)", () => {
  it("shows an expand button and one dot per device, with no names or tags on screen", () => {
    setup({ collapsed: true });

    expect(screen.getByRole("button", { name: "Expand device bar" })).toBeTruthy();
    const dots = screen.getAllByTestId("rail-device");
    expect(dots).toHaveLength(3);
    expect(screen.queryByText("Acme")).toBeNull();
    expect(screen.queryByText("N60-A1D1")).toBeNull();
  });

  it("names each dot for a screen reader and in its title, and gives its first letter", () => {
    setup({ collapsed: true });

    const dot = screen.getByRole("button", { name: "N60-A1D1" });
    expect(dot.getAttribute("title")).toBe("N60-A1D1");
    expect(dot.textContent).toContain("N");
  });

  it("colours a dot by the worst state of its device", () => {
    setup({ collapsed: true });

    expect(screen.getByRole("button", { name: "N60-A1D1" }).getAttribute("data-status")).toBe("reconnecting");
    expect(screen.getByRole("button", { name: "T80-A3D1" }).getAttribute("data-status")).toBe("error");
    expect(screen.getByRole("button", { name: "Idle board" }).getAttribute("data-status")).toBe("none");
  });

  it("acts like the full row when a dot is clicked", async () => {
    const p = setup({ collapsed: true });

    fireEvent.click(screen.getByRole("button", { name: "T80-A3D1" }));
    fireEvent.click(screen.getByRole("button", { name: "Idle board" }));

    expect(p.onSelectConnection).toHaveBeenCalledWith("com:t80");
    await waitFor(() => expect(p.onNewForDevice).toHaveBeenCalledWith("idle"));
  });

  it("marks the dot of the selected device", () => {
    setup({ collapsed: true, selectedConnectionId: "com:t80" });

    expect(screen.getByRole("button", { name: "T80-A3D1" }).getAttribute("aria-current")).toBe("true");
  });

  it("is 48 px wide", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rule = css.split("}").find((r) => r.includes(".srx-devbar--collapsed")) ?? "";

    expect(rule).toMatch(/width:\s*48px/);
  });
});

describe("DeviceBar toggle", () => {
  it("collapses with the button when it is open", () => {
    const p = setup();

    fireEvent.click(screen.getByRole("button", { name: "Collapse device bar" }));

    expect(p.onToggle).toHaveBeenCalledTimes(1);
  });

  it("expands with the button when it is collapsed", () => {
    const p = setup({ collapsed: true });

    fireEvent.click(screen.getByRole("button", { name: "Expand device bar" }));

    expect(p.onToggle).toHaveBeenCalledTimes(1);
  });

  it("tells a screen reader whether it is open", () => {
    setup();

    expect(screen.getByRole("button", { name: "Collapse device bar" }).getAttribute("aria-expanded")).toBe("true");
  });

  it("uses only theme variables for its colours (RL-19)", () => {
    const css = readFileSync(resolve(__dirname, "shell.css"), "utf8");
    const rules = css.split("}").filter((r) => /\.srx-(devbar|rail)/.test(r));

    expect(rules.length).toBeGreaterThan(0);
    for (const rule of rules) {
      expect(rule).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgb\(|hsl\(/);
    }
  });
});

describe("DeviceBar rail letters", () => {
  it("takes the whole first character of a name, also one outside the basic plane", () => {
    setup({ devices: [dev("a", "\u{1D56C}board"), dev("b", "路由器")], connections: [], collapsed: true });

    const letters = screen.getAllByTestId("rail-device").map((b) => b.textContent);

    expect(letters).toEqual(["\u{1D56C}", "路"]);
  });

  it("upper-cases a Latin letter", () => {
    setup({ devices: [dev("a", "n60")], connections: [], collapsed: true });

    expect(screen.getByTestId("rail-device").textContent).toBe("N");
  });
});

describe("DeviceBar tag placement (ui-gaps S5)", () => {
  it("puts the name button and the tag capsules in one row container", () => {
    setup();
    const item = screen.getByRole("listitem", { name: "N60-A1D1" });
    const nameButton = within(item).getByRole("button", { name: "N60-A1D1" });
    const capsule = within(item).getByText("Acme");
    const row = nameButton.parentElement;
    expect(row).not.toBe(item);
    expect(row?.className).toContain("srx-devbar__title");
    expect(row?.contains(capsule)).toBe(true);
  });
});
